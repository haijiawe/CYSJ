//! MCP stdio 子进程的 OS 级进程约束。
//!
//! Windows 默认用 Job Object 把子进程及其后代绑在同一个作业里：作业句柄关闭时
//! 整棵进程树被终止，可选设置进程内存和活跃进程数上限。它不是文件系统或
//! 网络沙箱，只解决“子进程逃跑/留孤儿/无限拉进程”这一类问题。
//!
//! 需要文件系统和网络隔离时，可显式启用 Windows AppContainer：子进程使用独立
//! 的 AppContainer SID，只有工作目录和启动命令被授予访问权限；默认不授予任何
//! 网络能力，因此没有网络出口。AppContainer 不是 chroot：系统目录、已显式授权
//! 的目录和部分带 `ALL APPLICATION PACKAGES` ACE 的路径仍可能可读，宿主应把
//! `filesystem_root` 指向专用的 MCP 工作目录。

use std::path::PathBuf;

use tokio::process::Child;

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
    #[tokio::test]
    async fn app_container_reads_existing_file_in_work_dir() {
        let directory = std::env::temp_dir().join(format!(
            "dimworld-appcontainer-read-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("创建测试目录");
        std::fs::write(directory.join("hello.txt"), "file-ok\r\n").expect("写入文本");
        let config = ProcessSandboxConfig::new()
            .app_container()
            .app_container_root(&directory);
        let (child, stdio) = SandboxedChild::spawn(
            SandboxedCommand {
                program: "cmd".into(),
                args: vec!["/C".into(), "type".into(), "hello.txt".into()],
                env: BTreeMap::new(),
                cwd: Some(directory.clone()),
                clear_env: false,
            },
            &config,
        )
        .expect("AppContainer 启动 cmd");
        let mut stdout = BufReader::new(stdio.stdout);
        let mut line = String::new();
        stdout.read_line(&mut line).await.expect("读取文件输出");
        assert_eq!(line.trim(), "file-ok");
        drop(child);
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[tokio::test]
    async fn app_container_runs_copied_exe_in_work_dir() {
        let directory = std::env::temp_dir().join(format!(
            "dimworld-appcontainer-exe-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("创建测试目录");
        std::fs::copy(
            r"C:\Windows\System32\whoami.exe",
            directory.join("whoami.exe"),
        )
        .expect("复制可执行文件");
        let config = ProcessSandboxConfig::new()
            .app_container()
            .app_container_root(&directory);
        let (child, stdio) = SandboxedChild::spawn(
            SandboxedCommand {
                program: "whoami.exe".into(),
                args: Vec::new(),
                env: BTreeMap::new(),
                cwd: Some(directory.clone()),
                clear_env: false,
            },
            &config,
        )
        .expect("AppContainer 启动复制的 exe");
        let mut stdout = BufReader::new(stdio.stdout);
        let mut text = String::new();
        stdout.read_to_string(&mut text).await.expect("读取 exe 输出");
        assert!(!text.trim().is_empty(), "exe 应输出当前用户");
        drop(child);
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[tokio::test]
    async fn app_container_blocks_read_and_write_outside_root() {
        let directory = std::env::temp_dir().join(format!(
            "dimworld-appcontainer-inside-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("创建测试目录");
        let profile = std::env::var_os("USERPROFILE").expect("缺少 USERPROFILE");
        let outside = std::path::PathBuf::from(profile).join(format!(
            "dimworld-appcontainer-outside-{}.txt",
            std::process::id()
        ));
        let outside_write = outside.with_extension("written.txt");
        let _ = std::fs::remove_file(&outside);
        let _ = std::fs::remove_file(&outside_write);
        std::fs::write(&outside, "outside-secret\r\n").expect("写入外部文件");

        let config = ProcessSandboxConfig::new()
            .app_container()
            .app_container_root(&directory);
        let (child, stdio) = SandboxedChild::spawn(
            SandboxedCommand {
                program: "cmd".into(),
                args: vec![
                    "/C".into(),
                    "type".into(),
                    outside.to_string_lossy().into_owned(),
                ],
                env: BTreeMap::new(),
                cwd: Some(directory.clone()),
                clear_env: false,
            },
            &config,
        )
        .expect("AppContainer 启动 cmd");
        let mut stdout = BufReader::new(stdio.stdout);
        let mut text = String::new();
        stdout.read_to_string(&mut text).await.expect("读取外部文件输出");
        assert!(
            !text.contains("outside-secret"),
            "AppContainer 不应读到工作目录外的文件: {text}"
        );
        drop(child);

        let (child, stdio) = SandboxedChild::spawn(
            SandboxedCommand {
                program: "cmd".into(),
                args: vec![
                    "/C".into(),
                    format!("echo leaked> {}", outside_write.display()),
                ],
                env: BTreeMap::new(),
                cwd: Some(directory.clone()),
                clear_env: false,
            },
            &config,
        )
        .expect("AppContainer 启动 cmd 写外部文件");
        let mut stderr = String::new();
        BufReader::new(stdio.stderr)
            .read_to_string(&mut stderr)
            .await
            .expect("读取外部写入错误输出");
        drop(child);
        assert!(
            !outside_write.exists(),
            "AppContainer 不应写到工作目录外的文件: stderr={stderr}"
        );

        let _ = std::fs::remove_file(&outside);
        let _ = std::fs::remove_file(&outside_write);
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[tokio::test]
    async fn app_container_can_run_exe_outside_root_without_recursive_grant() {
        let directory = std::env::temp_dir().join(format!(
            "dimworld-appcontainer-exe-root-{}",
            std::process::id()
        ));
        let bin = std::env::temp_dir().join(format!(
            "dimworld-appcontainer-exe-bin-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        let _ = std::fs::remove_dir_all(&bin);
        std::fs::create_dir_all(&directory).expect("创建测试目录");
        std::fs::create_dir_all(&bin).expect("创建命令目录");
        let executable = bin.join("whoami.exe");
        std::fs::copy(r"C:\Windows\System32\whoami.exe", &executable).expect("复制可执行文件");
        let config = ProcessSandboxConfig::new()
            .app_container()
            .app_container_root(&directory);
        let (child, stdio) = SandboxedChild::spawn(
            SandboxedCommand {
                program: executable.to_string_lossy().into_owned(),
                args: Vec::new(),
                env: BTreeMap::new(),
                cwd: Some(directory.clone()),
                clear_env: false,
            },
            &config,
        )
        .expect("AppContainer 启动工作目录外的 exe");
        let mut stdout = BufReader::new(stdio.stdout);
        let mut text = String::new();
        stdout.read_to_string(&mut text).await.expect("读取 exe 输出");
        assert!(!text.trim().is_empty(), "工作目录外的 exe 应正常执行");
        drop(child);
        let _ = std::fs::remove_dir_all(&bin);
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[tokio::test]
    async fn app_container_network_requires_capability() {
        let directory = std::env::temp_dir().join(format!(
            "dimworld-appcontainer-network-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("创建测试目录");
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("绑定本地端口");
        listener.set_nonblocking(true).expect("设置非阻塞");
        let port = listener.local_addr().expect("读取端口").port();

        let blocked = ProcessSandboxConfig::new()
            .app_container()
            .app_container_root(&directory);
        let (child, _stdio) = SandboxedChild::spawn(
            SandboxedCommand {
                program: "curl.exe".into(),
                args: vec![
                    "--noproxy".into(),
                    "*".into(),
                    "--max-time".into(),
                    "2".into(),
                    format!("http://127.0.0.1:{port}/"),
                ],
                env: BTreeMap::new(),
                cwd: Some(directory.clone()),
                clear_env: false,
            },
            &blocked,
        )
        .expect("AppContainer 启动 curl");
        assert!(
            !local_connection_within(&listener, Duration::from_millis(800)) .await,
            "未授予网络能力时不应连接成功"
        );
        drop(child);

        let allowed = ProcessSandboxConfig::new()
            .app_container()
            .app_container_root(&directory)
            .allow_network();
        let (child, stdio) = SandboxedChild::spawn(
            SandboxedCommand {
                program: "curl.exe".into(),
                args: vec![
                    "-sS".into(),
                    "--max-time".into(),
                    "5".into(),
                    "-o".into(),
                    "NUL".into(),
                    "-w".into(),
                    "%{http_code}".into(),
                    "http://example.com".into(),
                ],
                env: BTreeMap::new(),
                cwd: Some(directory.clone()),
                clear_env: false,
            },
            &allowed,
        )
        .expect("AppContainer 启动 curl");
        let mut stdout = BufReader::new(stdio.stdout);
        let mut body = String::new();
        stdout
            .read_to_string(&mut body)
            .await
            .expect("读取 curl 输出");
        let mut stderr = String::new();
        BufReader::new(stdio.stderr)
            .read_to_string(&mut stderr)
            .await
            .expect("读取 curl 错误输出");
        assert!(
            body.contains("200") || body.contains("301"),
            "授予网络能力后应能访问外网: stdout={body} stderr={stderr}"
        );
        drop(child);
        let _ = std::fs::remove_dir_all(&directory);
    }

    async fn local_connection_within(
        listener: &std::net::TcpListener,
        timeout: Duration,
    ) -> bool {
        let started = std::time::Instant::now();
        while started.elapsed() < timeout {
            match listener.accept() {
                Ok(_) => return true,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                Err(_) => return false,
            }
        }
        false
    }

    #[tokio::test]
    async fn app_container_runs_batch_file_in_work_dir() {
        let directory = std::env::temp_dir().join(format!(
            "dimworld appcontainer batch {}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("创建测试目录");
        std::fs::write(directory.join("hello.cmd"), "@echo off\r\necho batch-ok\r\n")
            .expect("写入批处理");
        let config = ProcessSandboxConfig::new()
            .app_container()
            .app_container_root(&directory);
        let (child, stdio) = SandboxedChild::spawn(
            SandboxedCommand {
                program: "hello.cmd".into(),
                args: Vec::new(),
                env: BTreeMap::new(),
                cwd: Some(directory.clone()),
                clear_env: false,
            },
            &config,
        )
        .expect("AppContainer 启动批处理");
        let mut stdout = BufReader::new(stdio.stdout);
        let mut line = String::new();
        stdout.read_line(&mut line).await.expect("读取批处理输出");
        let mut stderr = String::new();
        BufReader::new(stdio.stderr)
            .read_to_string(&mut stderr)
            .await
            .expect("读取批处理错误输出");
        assert_eq!(line.trim(), "batch-ok", "stderr={stderr}");
        drop(child);
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[tokio::test]
    async fn app_container_runs_batch_file_in_work_dir() {
        let directory = std::env::temp_dir().join(format!(
            "dimworld-appcontainer-batch-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("创建测试目录");
        std::fs::write(directory.join("hello.cmd"), "@echo off\r\necho batch-ok\r\n")
            .expect("写入批处理");
        let config = ProcessSandboxConfig::new()
            .app_container()
            .app_container_root(&directory);
        let (child, stdio) = SandboxedChild::spawn(
            SandboxedCommand {
                program: "hello.cmd".into(),
                args: Vec::new(),
                env: BTreeMap::new(),
                cwd: Some(directory.clone()),
                clear_env: false,
            },
            &config,
        )
        .expect("AppContainer 启动批处理");
        let mut stdout = BufReader::new(stdio.stdout);
        let mut line = String::new();
        stdout.read_line(&mut line).await.expect("读取批处理输出");
        assert_eq!(line.trim(), "batch-ok");
        drop(child);
        let _ = std::fs::remove_dir_all(&directory);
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

/// 一个已经启动并绑定 Job Object 的子进程。
///
/// 普通 stdio 子进程由 `tokio::process::Command` 启动后再 `attach`；AppContainer
/// 子进程必须用 `CreateProcessW` 在启动时带入安全能力，因此由平台模块直接
/// 返回 `SandboxedChild` 和三条管道。
#[cfg(windows)]
pub use platform::{SandboxedChild, SandboxedCommand, SandboxedStdio};

#[cfg(windows)]
mod platform {
    use super::{Child, ProcessSandboxConfig};
    use std::collections::BTreeMap;
    use std::ffi::c_void;
    use std::io;
    use std::mem::{size_of, zeroed};
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::MetadataExt;
    use std::os::windows::io::{FromRawHandle, RawHandle};
    use std::path::{Path, PathBuf};
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicU64, Ordering};

    use tokio::fs::File as TokioFile;

    use windows_sys::Win32::Foundation::{
        CloseHandle, GENERIC_EXECUTE, GENERIC_READ, GENERIC_WRITE, HANDLE, HANDLE_FLAG_INHERIT,
        HLOCAL, LocalFree, SetHandleInformation,
    };
    use windows_sys::Win32::Security::Authorization::{
        EXPLICIT_ACCESS_W, GRANT_ACCESS, GetNamedSecurityInfoW, NO_MULTIPLE_TRUSTEE, REVOKE_ACCESS,
        SE_FILE_OBJECT, SetEntriesInAclW, SetNamedSecurityInfoW, TRUSTEE_IS_SID,
        TRUSTEE_IS_UNKNOWN, TRUSTEE_W,
    };
    use windows_sys::Win32::Security::Isolation::{
        CreateAppContainerProfile, DeleteAppContainerProfile,
        DeriveAppContainerSidFromAppContainerName,
    };
    use windows_sys::Win32::Security::{
        ACL, CreateWellKnownSid, DACL_SECURITY_INFORMATION, FreeSid, NO_INHERITANCE, PSID,
        SECURITY_ATTRIBUTES, SECURITY_CAPABILITIES, SID_AND_ATTRIBUTES,
        SUB_CONTAINERS_AND_OBJECTS_INHERIT, WinCapabilityInternetClientSid,
        WinCapabilityPrivateNetworkClientServerSid,
    };
    use windows_sys::Win32::Storage::FileSystem::{DELETE, FILE_DELETE_CHILD};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
        JOB_OBJECT_LIMIT_JOB_MEMORY, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JobObjectExtendedLimitInformation, SetInformationJobObject,
    };
    use windows_sys::Win32::System::Pipes::CreatePipe;
    use windows_sys::Win32::System::Threading::{
        CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DeleteProcThreadAttributeList,
        EXTENDED_STARTUPINFO_PRESENT, InitializeProcThreadAttributeList, PROCESS_INFORMATION,
        PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, ResumeThread, STARTF_USESTDHANDLES,
        STARTUPINFOEXW, TerminateProcess, UpdateProcThreadAttribute,
    };

    const SE_GROUP_ENABLED: u32 = 4;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    const HRESULT_ALREADY_EXISTS: i32 = 0x8007_00B7u32 as i32;
    const PROC_THREAD_ATTRIBUTE_HANDLE_LIST: usize = 0x0002_0002;
    const WORK_DIR_RIGHTS: u32 =
        GENERIC_READ | GENERIC_WRITE | GENERIC_EXECUTE | DELETE | FILE_DELETE_CHILD;
    const READ_EXECUTE_RIGHTS: u32 = GENERIC_READ | GENERIC_EXECUTE;

    pub struct ProcessSandbox {
        job: HANDLE,
    }

    // 句柄只在本结构 Drop 时关闭一次，不跨线程读写。
    unsafe impl Send for ProcessSandbox {}
    unsafe impl Sync for ProcessSandbox {}

    impl ProcessSandbox {
        pub fn attach(child: &Child, config: ProcessSandboxConfig) -> io::Result<Self> {
            if config.app_container.is_some() {
                return Err(io::Error::other(
                    "AppContainer 必须在 CreateProcessW 启动时配置，不能 attach 到已启动进程",
                ));
            }
            let process = child
                .raw_handle()
                .ok_or_else(|| io::Error::other("MCP 子进程没有可用的进程句柄"))?;
            let sandbox = Self::create(&config)?;
            sandbox.assign(process as HANDLE)?;
            Ok(sandbox)
        }

        fn create(config: &ProcessSandboxConfig) -> io::Result<Self> {
            let job = unsafe { CreateJobObjectW(null(), null()) };
            if job.is_null() {
                return Err(io::Error::last_os_error());
            }
            let sandbox = Self { job };

            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { zeroed() };
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if let Some(bytes) = config.memory_bytes.filter(|bytes| *bytes > 0) {
                limits.BasicLimitInformation.LimitFlags |=
                    JOB_OBJECT_LIMIT_PROCESS_MEMORY | JOB_OBJECT_LIMIT_JOB_MEMORY;
                limits.ProcessMemoryLimit = bytes;
                limits.JobMemoryLimit = bytes;
            }
            if let Some(count) = config.max_processes.filter(|count| *count > 0) {
                limits.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
                limits.BasicLimitInformation.ActiveProcessLimit = count;
            }
            let configured = unsafe {
                SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    &limits as *const _ as *const c_void,
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                )
            };
            if configured == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(sandbox)
        }

        fn assign(&self, process: HANDLE) -> io::Result<()> {
            let assigned = unsafe { AssignProcessToJobObject(self.job, process) };
            if assigned == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }
    }

    impl Drop for ProcessSandbox {
        fn drop(&mut self) {
            // KILL_ON_JOB_CLOSE：最后一个作业句柄关闭时整棵进程树被终止。
            unsafe {
                CloseHandle(self.job);
            }
        }
    }

    /// 传给 Windows 原生启动器的 stdio 命令描述。
    #[derive(Debug, Clone)]
    pub struct SandboxedCommand {
        pub program: String,
        pub args: Vec<String>,
        pub env: BTreeMap<String, String>,
        pub cwd: Option<PathBuf>,
        pub clear_env: bool,
    }

    /// AppContainer 子进程的三条 stdio 管道，父进程侧已经是 tokio 文件。
    pub struct SandboxedStdio {
        pub stdin: TokioFile,
        pub stdout: TokioFile,
        pub stderr: TokioFile,
    }

    /// 由 `CreateProcessW` 创建、已加入 Job Object 的 AppContainer 子进程。
    ///
    /// 不暴露进程句柄；调用方只需要在丢弃时终止进程树。stdin/stdout/stderr
    /// 已从子进程结构中拆出，见 [`SandboxedStdio`]。
    pub struct SandboxedChild {
        process: HANDLE,
        _job: ProcessSandbox,
        _profile: Option<AppContainerGuard>,
    }

    // 进程句柄只在 Drop 和 start_kill 中使用，生命周期由 Mutex 串行化。
    unsafe impl Send for SandboxedChild {}

    impl SandboxedChild {
        pub fn spawn(
            command: SandboxedCommand,
            config: &ProcessSandboxConfig,
        ) -> io::Result<(Self, SandboxedStdio)> {
            let app = config.app_container.as_ref().ok_or_else(|| {
                io::Error::other("AppContainer 未启用，不能使用 SandboxedChild::spawn")
            })?;
            let work_dir = match command.cwd.as_deref() {
                Some(path) => canonical_dir(path)?,
                None => std::env::current_dir()?,
            };
            let root = match &app.filesystem_root {
                Some(path) => canonical_dir(path)?,
                None => work_dir.clone(),
            };
            if !work_dir.starts_with(&root) {
                return Err(io::Error::other(format!(
                    "MCP work_dir {} 不在 AppContainer 文件系统根 {} 内",
                    work_dir.display(),
                    root.display()
                )));
            }
            // 先规范化 work_dir，再解析命令：`.\server.exe` 这类相对显式路径
            // 必须相对子进程真正的当前目录，而不是宿主碰巧所在的目录。
            let program = resolve_program(&command.program, Some(&work_dir))?;
            let prepared = prepare_command(&program, &command.args)?;

            let mut profile = AppContainerGuard::create()?;
            profile.grant_dir(&root, WORK_DIR_RIGHTS)?;
            // 不给命令目录递归刷 ACL：目录可能包含成千上万个文件，设置 DACL
            // 会触发继承传播。系统目录通常已有 ALL APPLICATION PACKAGES 读权限；
            // 用户目录则只授权命令文件本身，目录遍历由用户配置或上层负责。
            if !prepared.program.starts_with(&root)
                && let Err(error) = profile.grant_file(&prepared.program)
            {
                tracing::debug!(
                    target: "dimworld_agent::mcp",
                    "AppContainer 授权命令文件失败: {} ({error})",
                    prepared.program.display()
                );
            }

            let environment = environment_block(command.clear_env, &command.env)?;
            let stdin_pipe = PipePair::new()?;
            let stdout_pipe = PipePair::new()?;
            let stderr_pipe = PipePair::new()?;
            stdin_pipe.make_parent_write_non_inheritable()?;
            stdout_pipe.make_parent_read_non_inheritable()?;
            stderr_pipe.make_parent_read_non_inheritable()?;
            let (stdin_read, stdin_write) = stdin_pipe.raw();
            let (stdout_read, stdout_write) = stdout_pipe.raw();
            let (stderr_read, stderr_write) = stderr_pipe.raw();

            let job = ProcessSandbox::create(config)?;
            let mut attribute_size = 0usize;
            unsafe {
                InitializeProcThreadAttributeList(null_mut(), 2, 0, &mut attribute_size);
            }
            if attribute_size == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut attribute_buffer =
                vec![0usize; attribute_size.div_ceil(size_of::<usize>())];
            let attribute_list = attribute_buffer.as_mut_ptr() as *mut c_void;
            let initialized = unsafe {
                InitializeProcThreadAttributeList(attribute_list, 2, 0, &mut attribute_size)
            };
            if initialized == 0 {
                return Err(io::Error::last_os_error());
            }
            let attribute_guard =
                ProcThreadAttributeGuard { list: attribute_list as *mut _ };

            let mut capability_storage = [[0u8; 256]; 2];
            let mut capabilities_list = [
                SID_AND_ATTRIBUTES {
                    Sid: null_mut(),
                    Attributes: SE_GROUP_ENABLED,
                },
                SID_AND_ATTRIBUTES {
                    Sid: null_mut(),
                    Attributes: SE_GROUP_ENABLED,
                },
            ];
            let mut capabilities = SECURITY_CAPABILITIES {
                AppContainerSid: profile.sid,
                Capabilities: null_mut(),
                CapabilityCount: 0,
                Reserved: 0,
            };
            if app.allow_network {
                // internetClient 放行公网，privateNetworkClientServer 放行
                // 私有网络；两个都给才符合“允许网络”的直觉语义。
                for (index, sid_type) in [
                    WinCapabilityInternetClientSid,
                    WinCapabilityPrivateNetworkClientServerSid,
                ]
                .into_iter()
                .enumerate()
                {
                    let mut capability_len = capability_storage[index].len() as u32;
                    let created = unsafe {
                        CreateWellKnownSid(
                            sid_type,
                            null_mut(),
                            capability_storage[index].as_mut_ptr() as PSID,
                            &mut capability_len,
                        )
                    };
                    if created == 0 {
                        return Err(io::Error::last_os_error());
                    }
                    capabilities_list[index].Sid =
                        capability_storage[index].as_mut_ptr() as PSID;
                }
                capabilities.Capabilities = capabilities_list.as_mut_ptr();
                capabilities.CapabilityCount = capabilities_list.len() as u32;
            }
            let updated = unsafe {
                UpdateProcThreadAttribute(
                    attribute_list,
                    0,
                    PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES as usize,
                    &capabilities as *const _ as *const c_void,
                    size_of::<SECURITY_CAPABILITIES>(),
                    null_mut(),
                    null(),
                )
            };
            if updated == 0 {
                return Err(io::Error::last_os_error());
            }

            // CreateProcessW 传 bInheritHandles=TRUE 时默认会继承宿主所有可继承
            // 句柄；把继承列表收窄到三条 stdio 管道，避免把宿主的文件、socket
            // 等句柄泄漏给不受信任的 MCP 子进程。
            let inherited: [HANDLE; 3] = [stdin_read, stdout_write, stderr_write];
            let handle_list = unsafe {
                UpdateProcThreadAttribute(
                    attribute_list,
                    0,
                    PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
                    inherited.as_ptr() as *const c_void,
                    size_of::<HANDLE>() * inherited.len(),
                    null_mut(),
                    null(),
                )
            };
            if handle_list == 0 {
                return Err(io::Error::last_os_error());
            }

            let mut startup: STARTUPINFOEXW = unsafe { zeroed() };
            startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
            startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
            startup.StartupInfo.hStdInput = stdin_read;
            startup.StartupInfo.hStdOutput = stdout_write;
            startup.StartupInfo.hStdError = stderr_write;
            startup.lpAttributeList = attribute_list as *mut _;

            let application = wide_os(prepared.application.as_os_str());
            let mut command_line = wide_str(&prepared.command_line);
            let current_directory = wide_os(work_dir.as_os_str());
            let environment_ptr = environment
                .as_ref()
                .map(|block| block.as_ptr() as *const c_void)
                .unwrap_or(null());
            let mut process_info: PROCESS_INFORMATION = unsafe { zeroed() };
            let created = unsafe {
                CreateProcessW(
                    application.as_ptr(),
                    command_line.as_mut_ptr(),
                    null(),
                    null(),
                    1,
                    CREATE_SUSPENDED | EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
                    environment_ptr,
                    current_directory.as_ptr(),
                    &startup as *const _ as *const _,
                    &mut process_info,
                )
            };
            if created == 0 {
                return Err(io::Error::other(format!(
                    "AppContainer 启动 MCP 命令失败（{}）: {}",
                    prepared.application.display(),
                    io::Error::last_os_error()
                )));
            }
            drop(attribute_guard);
            unsafe {
                CloseHandle(stdin_read);
                CloseHandle(stdout_write);
                CloseHandle(stderr_write);
            }
            if let Err(error) = job.assign(process_info.hProcess) {
                unsafe {
                    TerminateProcess(process_info.hProcess, 1);
                    CloseHandle(process_info.hThread);
                    CloseHandle(process_info.hProcess);
                }
                return Err(error);
            }
            let resumed = unsafe { ResumeThread(process_info.hThread) };
            unsafe {
                CloseHandle(process_info.hThread);
            }
            if resumed == u32::MAX {
                unsafe {
                    TerminateProcess(process_info.hProcess, 1);
                    CloseHandle(process_info.hProcess);
                }
                return Err(io::Error::last_os_error());
            }

            let stdin = unsafe { std::fs::File::from_raw_handle(stdin_write as RawHandle) };
            let stdout = unsafe { std::fs::File::from_raw_handle(stdout_read as RawHandle) };
            let stderr = unsafe { std::fs::File::from_raw_handle(stderr_read as RawHandle) };
            // 父进程侧句柄已转交给 std::fs::File；PipePair 不能再关一遍。
            std::mem::forget(stdin_pipe);
            std::mem::forget(stdout_pipe);
            std::mem::forget(stderr_pipe);
            let child = Self {
                process: process_info.hProcess,
                _job: job,
                _profile: Some(profile),
            };
            Ok((
                child,
                SandboxedStdio {
                    stdin: TokioFile::from_std(stdin),
                    stdout: TokioFile::from_std(stdout),
                    stderr: TokioFile::from_std(stderr),
                },
            ))
        }

        pub fn start_kill(&mut self) {
            self.terminate();
        }

        fn terminate(&self) {
            unsafe {
                TerminateProcess(self.process, 1);
                // 等进程真正退出再让 AppContainer profile / ACE 清理，
                // 避免子进程仍在读工作目录时撤销 DACL。
                WaitForSingleObject(self.process, 5_000);
            }
        }
    }

    impl Drop for SandboxedChild {
        fn drop(&mut self) {
            self.terminate();
            unsafe {
                CloseHandle(self.process);
            }
        }
    }

    struct ProcThreadAttributeGuard {
        list: *mut c_void,
    }

    impl Drop for ProcThreadAttributeGuard {
        fn drop(&mut self) {
            unsafe {
                DeleteProcThreadAttributeList(self.list as *mut _);
            }
        }
    }

    struct PipePair {
        read: HANDLE,
        write: HANDLE,
    }

    impl PipePair {
        fn new() -> io::Result<Self> {
            let attributes = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: null_mut(),
                bInheritHandle: 1,
            };
            let mut read = null_mut();
            let mut write = null_mut();
            let created = unsafe { CreatePipe(&mut read, &mut write, &attributes, 0) };
            if created == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Self { read, write })
        }

        fn make_parent_read_non_inheritable(&self) -> io::Result<()> {
            let ok = unsafe { SetHandleInformation(self.read, HANDLE_FLAG_INHERIT, 0) };
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }

        fn make_parent_write_non_inheritable(&self) -> io::Result<()> {
            let ok = unsafe { SetHandleInformation(self.write, HANDLE_FLAG_INHERIT, 0) };
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }

        fn raw(&self) -> (HANDLE, HANDLE) {
            (self.read, self.write)
        }
    }

    impl Drop for PipePair {
        fn drop(&mut self) {
            unsafe {
                if !self.read.is_null() {
                    CloseHandle(self.read);
                }
                if !self.write.is_null() {
                    CloseHandle(self.write);
                }
            }
        }
    }

    struct AppContainerGuard {
        name: String,
        sid: PSID,
        granted: Vec<PathBuf>,
    }

    impl AppContainerGuard {
        fn create() -> io::Result<Self> {
            static NEXT: AtomicU64 = AtomicU64::new(1);
            let name = format!(
                "Dimworld.Mcp.{}.{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            );
            let name_wide = wide_str(&name);
            let display = wide_str("Dimworld MCP sandbox");
            let description = wide_str("Dimworld MCP stdio sandbox");
            let mut sid: PSID = null_mut();
            let mut result = unsafe {
                CreateAppContainerProfile(
                    name_wide.as_ptr(),
                    display.as_ptr(),
                    description.as_ptr(),
                    null(),
                    0,
                    &mut sid,
                )
            };
            if result != 0 {
                if result != HRESULT_ALREADY_EXISTS {
                    return Err(io::Error::other(format!(
                        "创建 AppContainer 配置失败: HRESULT 0x{result:08X}"
                    )));
                }
                result = unsafe {
                    DeriveAppContainerSidFromAppContainerName(name_wide.as_ptr(), &mut sid)
                };
                if result != 0 {
                    return Err(io::Error::other(format!(
                        "读取 AppContainer SID 失败: HRESULT 0x{result:08X}"
                    )));
                }
            }
            Ok(Self {
                name,
                sid,
                granted: Vec::new(),
            })
        }

        fn grant_dir(&mut self, path: &Path, rights: u32) -> io::Result<()> {
            let sid = self.sid;
            // 直接记录到 self.granted：递归中途失败时，已经写入的 ACE
            // 仍然能在 Drop 里回滚，不能只依赖整棵树成功后的返回值。
            grant_tree(path, sid, rights, &mut self.granted)
        }

        fn grant_file(&mut self, path: &Path) -> io::Result<()> {
            set_ace(
                path,
                self.sid,
                READ_EXECUTE_RIGHTS,
                GRANT_ACCESS,
                NO_INHERITANCE,
            )?;
            self.granted.push(path.to_path_buf());
            Ok(())
        }
    }

    impl Drop for AppContainerGuard {
        fn drop(&mut self) {
            // 先移除子项，再移除根；避免根 ACE 先消失后子项失去继承来源。
            for path in self.granted.drain(..).rev() {
                if let Err(error) = remove_ace(&path, self.sid) {
                    tracing::debug!(
                        target: "dimworld_agent::mcp",
                        "清理 AppContainer ACE 失败: {} ({error})",
                        path.display()
                    );
                }
            }
            let name = wide_str(&self.name);
            unsafe {
                DeleteAppContainerProfile(name.as_ptr());
                FreeSid(self.sid);
            }
        }
    }

    fn grant_tree(
        path: &Path,
        sid: PSID,
        rights: u32,
        granted: &mut Vec<PathBuf>,
    ) -> io::Result<()> {
        let metadata = std::fs::symlink_metadata(path)?;
        if metadata.file_type().is_symlink()
            || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        {
            // 不跟随 symlink / junction / mount point：它们可能把授权范围
            // 扩展到根目录之外，也会让递归 ACL 扫描失控。
            return Ok(());
        }
        let inheritance = if metadata.is_dir() {
            SUB_CONTAINERS_AND_OBJECTS_INHERIT
        } else {
            NO_INHERITANCE
        };
        set_ace(path, sid, rights, GRANT_ACCESS, inheritance)?;
        granted.push(path.to_path_buf());
        if metadata.is_dir() {
            for entry in std::fs::read_dir(path)? {
                let entry = entry?;
                grant_tree(&entry.path(), sid, rights, granted)?;
            }
        }
        Ok(())
    }

    fn set_ace(
        path: &Path,
        sid: PSID,
        rights: u32,
        mode: i32,
        inheritance: u32,
    ) -> io::Result<()> {
        let path_wide = wide_os(path.as_os_str());
        let mut old_dacl: *mut ACL = null_mut();
        let mut descriptor = null_mut();
        let result = unsafe {
            GetNamedSecurityInfoW(
                path_wide.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                &mut old_dacl,
                null_mut(),
                &mut descriptor,
            )
        };
        if result != 0 {
            return Err(io::Error::from_raw_os_error(result as i32));
        }
        let entry = EXPLICIT_ACCESS_W {
            grfAccessPermissions: rights,
            grfAccessMode: mode,
            grfInheritance: inheritance,
            Trustee: TRUSTEE_W {
                pMultipleTrustee: null_mut(),
                MultipleTrusteeOperation: NO_MULTIPLE_TRUSTEE,
                TrusteeForm: TRUSTEE_IS_SID,
                TrusteeType: TRUSTEE_IS_UNKNOWN,
                ptstrName: sid as *mut u16,
            },
        };
        let mut new_dacl: *mut ACL = null_mut();
        let result = unsafe { SetEntriesInAclW(1, &entry, old_dacl, &mut new_dacl) };
        if result != 0 {
            unsafe {
                LocalFree(descriptor as HLOCAL);
            }
            return Err(io::Error::from_raw_os_error(result as i32));
        }
        let result = unsafe {
            SetNamedSecurityInfoW(
                path_wide.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                new_dacl,
                null_mut(),
            )
        };
        unsafe {
            LocalFree(new_dacl as HLOCAL);
            LocalFree(descriptor as HLOCAL);
        }
        if result != 0 {
            return Err(io::Error::from_raw_os_error(result as i32));
        }
        Ok(())
    }

    fn remove_ace(path: &Path, sid: PSID) -> io::Result<()> {
        set_ace(path, sid, 0, REVOKE_ACCESS, NO_INHERITANCE)
    }

    fn canonical_dir(path: &Path) -> io::Result<PathBuf> {
        let canonical = simplify_path(std::fs::canonicalize(path)?);
        if !canonical.is_dir() {
            return Err(io::Error::other(format!(
                "{} 不是目录",
                path.display()
            )));
        }
        Ok(canonical)
    }

    fn simplify_path(path: PathBuf) -> PathBuf {
        let text = path.to_string_lossy();
        if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
        path
    }

    fn resolve_program(program: &str, cwd: Option<&Path>) -> io::Result<PathBuf> {
        let path = Path::new(program);
        let explicit = path.is_absolute()
            || program.contains('\\')
            || program.contains('/');
        if explicit {
            // `.\server.exe` 这类相对显式路径要相对 MCP 的 work_dir 解析，
            // 不能落到宿主自己的 current_dir()。
            let base = if path.is_absolute() {
                path.to_path_buf()
            } else {
                let directory = cwd
                    .map(Path::to_path_buf)
                    .or_else(|| std::env::current_dir().ok())
                    .unwrap_or_default();
                directory.join(path)
            };
            return find_program(&base).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("找不到 MCP 命令: {program}"),
                )
            });
        }
        let mut directories = Vec::new();
        if let Some(cwd) = cwd {
            directories.push(cwd.to_path_buf());
        } else if let Ok(cwd) = std::env::current_dir() {
            directories.push(cwd);
        }
        if let Some(paths) = std::env::var_os("PATH") {
            directories.extend(
                std::env::split_paths(&paths).filter(|path| !path.as_os_str().is_empty()),
            );
        }
        for directory in directories {
            let candidate = directory.join(path);
            if let Some(found) = find_program(&candidate) {
                return Ok(found);
            }
        }
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("在 PATH 中找不到 MCP 命令: {program}"),
        ))
    }

    fn find_program(base: &Path) -> Option<PathBuf> {
        if base.is_file() {
            return Some(base.to_path_buf());
        }
        let extensions = std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
        if base.extension().is_none() {
            for extension in extensions.split(';').filter(|ext| !ext.is_empty()) {
                let candidate = base.with_extension(extension.trim_start_matches('.'));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
        None
    }

    struct PreparedCommand {
        application: PathBuf,
        command_line: String,
        program: PathBuf,
    }

    fn prepare_command(program: &Path, args: &[String]) -> io::Result<PreparedCommand> {
        let extension = program
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if extension == "cmd" || extension == "bat" {
            let comspec = std::env::var_os("COMSPEC")
                .map(PathBuf::from)
                .filter(|path| path.is_file())
                .unwrap_or_else(|| PathBuf::from(r"C:\Windows\System32\cmd.exe"));
            let program_text = program.to_str().ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "MCP 命令路径不是有效 UTF-8")
            })?;
            let mut inner = String::from("call ");
            push_cmd_quoted(&mut inner, program_text);
            for argument in args {
                inner.push(' ');
                push_cmd_quoted(&mut inner, argument);
            }
            let mut command_line = String::new();
            push_quoted(&mut command_line, &comspec.to_string_lossy());
            command_line.push_str(" /D /S /C \"");
            command_line.push_str(&inner);
            command_line.push('"');
            return Ok(PreparedCommand {
                application: comspec,
                command_line,
                program: program.to_path_buf(),
            });
        }
        let program_text = program.to_str().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "MCP 命令路径不是有效 UTF-8")
        })?;
        let mut command_line = String::new();
        push_quoted(&mut command_line, program_text);
        for argument in args {
            command_line.push(' ');
            push_quoted(&mut command_line, argument);
        }
        Ok(PreparedCommand {
            application: program.to_path_buf(),
            command_line,
            program: program.to_path_buf(),
        })
    }

    fn push_cmd_quoted(output: &mut String, argument: &str) {
        let needs_quotes = argument.is_empty()
            || argument.chars().any(|character| {
                matches!(
                    character,
                    ' ' | '\t' | '"' | '&' | '|' | '<' | '>' | '^' | '(' | ')'
                )
            });
        if !needs_quotes {
            output.push_str(argument);
            return;
        }
        output.push('"');
        for character in argument.chars() {
            if character == '"' {
                output.push_str("\"\"");
            } else {
                output.push(character);
            }
        }
        output.push('"');
    }

    fn push_quoted(output: &mut String, argument: &str) {
        if !argument.is_empty()
            && !argument
                .chars()
                .any(|character| character == ' ' || character == '\t' || character == '"')
        {
            output.push_str(argument);
            return;
        }
        output.push('"');
        let mut backslashes = 0usize;
        for character in argument.chars() {
            match character {
                '\\' => backslashes += 1,
                '"' => {
                    output.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                    output.push('"');
                    backslashes = 0;
                }
                _ => {
                    output.extend(std::iter::repeat_n('\\', backslashes));
                    output.push(character);
                    backslashes = 0;
                }
            }
        }
        output.extend(std::iter::repeat_n('\\', backslashes * 2));
        output.push('"');
    }

    fn environment_block(
        clear_env: bool,
        environment: &BTreeMap<String, String>,
    ) -> io::Result<Option<Vec<u16>>> {
        if !clear_env && environment.is_empty() {
            return Ok(None);
        }
        let mut variables: BTreeMap<String, (String, String)> = BTreeMap::new();
        if !clear_env {
            for (key, value) in std::env::vars_os() {
                let key = key.to_string_lossy().into_owned();
                let value = value.to_string_lossy().into_owned();
                variables.insert(key.to_ascii_uppercase(), (key, value));
            }
        }
        for (key, value) in environment {
            if key.is_empty() || key.contains('\0') || value.contains('\0') || key.contains('=') {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "MCP 环境变量包含非法字符",
                ));
            }
            variables.insert(key.to_ascii_uppercase(), (key.clone(), value.clone()));
        }
        let mut block = Vec::new();
        for (_, (key, value)) in variables {
            block.extend(key.encode_utf16());
            block.push(b'=' as u16);
            block.extend(value.encode_utf16());
            block.push(0);
        }
        block.push(0);
        Ok(Some(block))
    }

    fn wide_str(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn wide_os(value: &std::ffi::OsStr) -> Vec<u16> {
        value.encode_wide().chain(std::iter::once(0)).collect()
    }

    #[cfg(test)]
    mod tests {
        use super::{environment_block, push_quoted, resolve_program};
        use std::collections::BTreeMap;

        #[test]
        fn quotes_arguments_like_create_process() {
            let mut output = String::new();
            push_quoted(&mut output, "plain");
            output.push(' ');
            push_quoted(&mut output, "two words");
            output.push(' ');
            push_quoted(&mut output, r#"a"b"#);
            output.push(' ');
            push_quoted(&mut output, r#"C:\path with space\"#);
            assert_eq!(
                output,
                r#"plain "two words" "a\"b" "C:\path with space\\""#
            );
        }

        #[test]
        fn environment_block_is_utf16_and_sorted() {
            let mut environment = BTreeMap::new();
            environment.insert("B".into(), "2".into());
            environment.insert("A".into(), "1".into());
            let block = environment_block(true, &environment)
                .expect("环境块")
                .expect("非空环境块");
            let text: Vec<u16> = "A=1\0B=2\0\0".encode_utf16().collect();
            assert_eq!(block, text);
        }

        #[test]
        fn resolves_cmd_from_path() {
            let program = resolve_program("cmd", None).expect("cmd 应在 PATH 中");
            assert!(program.is_file());
        }

        #[test]
        fn resolves_explicit_relative_program_against_work_dir() {
            let directory = std::env::temp_dir().join(format!(
                "dimworld-resolve-program-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&directory);
            std::fs::create_dir_all(&directory).expect("创建测试目录");
            std::fs::write(directory.join("server.exe"), b"").expect("写入占位程序");
            let found = resolve_program(".\\server.exe", Some(&directory)).expect("应解析相对命令");
            assert_eq!(found, directory.join("server.exe"));
            let _ = std::fs::remove_dir_all(&directory);
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use super::{Child, ProcessSandboxConfig};
    use std::io;

    /// 非 Windows 平台暂不提供 Job Object；返回空守卫保持调用方代码一致。
    pub struct ProcessSandbox;

    impl ProcessSandbox {
        pub fn attach(_child: &Child, _config: ProcessSandboxConfig) -> io::Result<Self> {
            Ok(Self)
        }
    }
}

pub use platform::ProcessSandbox;

#[cfg(all(test, windows))]
mod tests {
    use super::{
        ProcessSandbox, ProcessSandboxConfig, SandboxedChild, SandboxedCommand,
    };
    use std::collections::BTreeMap;
    use std::process::Stdio;
    use std::time::Duration;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
    use tokio::process::Command;

    #[tokio::test]
    async fn dropping_job_object_kills_the_child() {
        let mut child = Command::new("cmd")
            .args(["/C", "ping", "-n", "30", "127.0.0.1"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("启动测试子进程");
        let sandbox = ProcessSandbox::attach(&child, ProcessSandboxConfig::default())
            .expect("绑定 Job Object");
        drop(sandbox);
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(
            child.try_wait().expect("查询子进程状态").is_some(),
            "Job Object 关闭后子进程应被终止"
        );
    }

    #[tokio::test]
    async fn app_container_runs_and_captures_stdout() {
        let directory = std::env::temp_dir().join(format!(
            "dimworld-appcontainer-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("创建测试目录");
        let config = ProcessSandboxConfig::new()
            .app_container()
            .app_container_root(&directory);
        let (child, stdio) = SandboxedChild::spawn(
            SandboxedCommand {
                program: "cmd".into(),
                args: vec!["/C".into(), "echo appcontainer-ok".into()],
                env: BTreeMap::new(),
                cwd: Some(directory.clone()),
                clear_env: false,
            },
            &config,
        )
        .expect("AppContainer 启动 cmd");
        let mut stdout = BufReader::new(stdio.stdout);
        let mut line = String::new();
        stdout.read_line(&mut line).await.expect("读取子进程输出");
        assert_eq!(line.trim(), "appcontainer-ok");
        drop(child);
        let _ = std::fs::remove_dir_all(&directory);
    }
}
