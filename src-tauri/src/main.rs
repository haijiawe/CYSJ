//! CYSJ 桌面壳（Tauri 3 预览版）。
//!
//! 壳本身只负责三件事：找一块空闲回环端口拉起 `dimworld-cli`、等健康检查通过、
//! 用 Tauri 窗口承载现有 Web 工作台；窗口关闭后再把子进程收掉。业务逻辑、数据目录、
//! 模型配置全部仍由 `dimworld-cli` 负责，避免桌面壳和 Web 服务各维护一套。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

// 最小宽度保持在 1024：工作台在 960px 及以下会切到隐藏左右栏的窄屏布局，
// 桌面窗口缩到那个宽度反而丢失角色列表；1024 起仍是完整桌面布局。
const MIN_WINDOW_WIDTH: f64 = 1024.0;
const MIN_WINDOW_HEIGHT: f64 = 660.0;
const DEFAULT_WINDOW_WIDTH: f64 = 1440.0;
const DEFAULT_WINDOW_HEIGHT: f64 = 900.0;
const SCREEN_MARGIN: f64 = 96.0;

fn initial_window_size(app: &tauri::App) -> (f64, f64) {
    let (available_width, available_height) = match app.primary_monitor().ok().flatten() {
        Some(monitor) => {
            let scale = monitor.scale_factor();
            let size = monitor.size();
            (
                size.width as f64 / scale - SCREEN_MARGIN,
                size.height as f64 / scale - SCREEN_MARGIN,
            )
        }
        None => (DEFAULT_WINDOW_WIDTH, DEFAULT_WINDOW_HEIGHT),
    };
    (
        DEFAULT_WINDOW_WIDTH
            .min(available_width)
            .max(MIN_WINDOW_WIDTH),
        DEFAULT_WINDOW_HEIGHT
            .min(available_height)
            .max(MIN_WINDOW_HEIGHT),
    )
}

fn resolve_web_dir(app: &tauri::App) -> Result<PathBuf> {
    if let Some(raw) = std::env::var_os("CYSJ_WEB_DIR") {
        let path = PathBuf::from(raw);
        if path.join("index.html").is_file() {
            return Ok(path);
        }
        bail!("CYSJ_WEB_DIR 指向的目录缺少 index.html: {}", path.display());
    }
    let mut candidates = Vec::new();
    if let Ok(resource_dir) = app.path().resource_dir() {
        candidates.push(resource_dir.join("web"));
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    candidates.push(cwd.join("web"));
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        // 开发态 exe 在 target/debug 或 src-tauri/target/debug，向上找仓库根的 web/；
        // 打包态 exe 同目录或 resource_dir 下自带 web/。
        let mut current = Some(dir);
        for _ in 0..6 {
            let Some(directory) = current else { break };
            candidates.push(directory.join("web"));
            current = directory.parent();
        }
    }
    for candidate in &candidates {
        if candidate.join("index.html").is_file() {
            return Ok(candidate.clone());
        }
    }
    let searched = candidates
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join("；");
    bail!(
        "找不到 Web 前端目录（需要 index.html）。已查找：{searched}。请设置 CYSJ_WEB_DIR，或运行 scripts/build-desktop.ps1 生成完整运行目录"
    );
}

fn resolve_data_dir(app: &tauri::App) -> PathBuf {
    for key in ["DIMWORLD_DATA_DIR", "CYSJ_DATA_DIR"] {
        if let Some(raw) = std::env::var_os(key) {
            return PathBuf::from(raw);
        }
    }
    // 开发态源码仓库旁边就是部署目录时，沿用已有运行数据；正式安装走系统应用数据目录。
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let sibling = cwd.join("../CYSJ/data");
    if sibling.is_dir() {
        return sibling.canonicalize().unwrap_or(sibling);
    }
    app.path()
        .app_data_dir()
        .unwrap_or_else(|_| cwd.join("data"))
}

fn resolve_cli(app: &tauri::App) -> Result<PathBuf> {
    if let Some(raw) = std::env::var_os("DIMWORLD_CLI_BIN") {
        let path = PathBuf::from(raw);
        if path.is_file() {
            return Ok(path);
        }
        bail!("DIMWORLD_CLI_BIN 指向的文件不存在: {}", path.display());
    }
    let exe = std::env::current_exe().context("无法获取桌面壳可执行文件路径")?;
    let cli_name = format!("dimworld-cli{}", std::env::consts::EXE_SUFFIX);
    let profile = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    let mut candidates = Vec::new();
    if let Ok(resource_dir) = app.path().resource_dir() {
        candidates.push(resource_dir.join(&cli_name));
        candidates.push(resource_dir.join("bin").join(&cli_name));
    }
    if let Some(dir) = exe.parent() {
        candidates.push(dir.join(&cli_name));
        // 兼容不经打包脚本、直接在仓库里分别 cargo build 的调试方式。
        let mut current = Some(dir);
        for _ in 0..6 {
            let Some(directory) = current else { break };
            candidates.push(directory.join("target").join(profile).join(&cli_name));
            current = directory.parent();
        }
    }
    for candidate in &candidates {
        if candidate.is_file() {
            return Ok(candidate.clone());
        }
    }
    let searched = candidates
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join("；");
    bail!(
        "找不到 {cli_name}。已查找：{searched}。请运行 scripts/build-desktop.ps1 生成完整运行目录，或设置 DIMWORLD_CLI_BIN"
    );
}

fn pick_free_port() -> Result<u16> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).context("无法为本地服务分配空闲端口")?;
    let port = listener.local_addr()?.port();
    drop(listener);
    Ok(port)
}

fn launch_backend(app: &tauri::App, port: u16) -> Result<Child> {
    let cli = resolve_cli(app)?;
    let data_dir = resolve_data_dir(app);
    let web_dir = resolve_web_dir(app)?;
    std::fs::create_dir_all(&data_dir)
        .with_context(|| format!("无法创建数据目录 {}", data_dir.display()))?;
    let log_dir = data_dir.join("logs");
    std::fs::create_dir_all(&log_dir)
        .with_context(|| format!("无法创建日志目录 {}", log_dir.display()))?;
    let log_path = log_dir.join("desktop-backend.log");
    let log_file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .with_context(|| format!("无法打开后端日志 {}", log_path.display()))?;

    let mut command = Command::new(&cli);
    command
        .arg("--host")
        .arg("127.0.0.1")
        .arg("--port")
        .arg(port.to_string())
        .arg("--data-dir")
        .arg(&data_dir)
        .arg("--web-dir")
        .arg(&web_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(log_file));
    // 桌面版默认启用 SQLite 消息库；只有排障时才用环境变量显式回退到 JSONL。
    if std::env::var("CYSJ_DESKTOP_NO_MESSAGES_DB").ok().as_deref() == Some("1") {
        command.arg("--no-messages-db");
    }
    #[cfg(windows)]
    command.creation_flags(CREATE_NO_WINDOW);

    let mut child = command
        .spawn()
        .with_context(|| format!("无法启动本地服务 {}", cli.display()))?;
    wait_for_health(&mut child, port, &log_path)?;
    Ok(child)
}

fn wait_for_health(child: &mut Child, port: u16, log_path: &Path) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(45);
    while Instant::now() < deadline {
        if let Some(status) = child.try_wait().context("等待本地服务退出状态失败")? {
            bail!(
                "本地服务提前退出（退出码 {status}），可能已有另一个 CYSJ 实例占用了同一数据目录；后端日志：{}",
                log_path.display()
            );
        }
        if let Ok(mut stream) = TcpStream::connect_timeout(
            &format!("127.0.0.1:{port}").parse()?,
            Duration::from_millis(300),
        ) {
            let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
            let request = format!(
                "GET /api/health HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
            );
            if stream.write_all(request.as_bytes()).is_ok() {
                let mut response = String::new();
                let _ = stream.read_to_string(&mut response);
                if response.contains("\"ok\":true") {
                    return Ok(());
                }
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let _ = child.kill();
    let _ = child.wait();
    bail!(
        "等待本地服务健康检查超时（45 秒），后端日志：{}",
        log_path.display()
    );
}

fn main() {
    if let Err(err) = run() {
        report_startup_error(&format!("CYSJ 启动失败：{err:#}"));
        std::process::exit(1);
    }
}

fn report_startup_error(message: &str) {
    eprintln!("{message}");
    let log_path = std::env::temp_dir().join("CYSJ-desktop-error.log");
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
    {
        let _ = writeln!(file, "{message}");
    }
    #[cfg(windows)]
    show_error_dialog(&format!("{message}\n\n错误日志：{}", log_path.display()));
}

#[cfg(windows)]
fn show_error_dialog(message: &str) {
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(
            hwnd: *mut core::ffi::c_void,
            text: *const u16,
            caption: *const u16,
            utype: u32,
        ) -> i32;
    }

    let caption: Vec<u16> = std::ffi::OsStr::new("CYSJ")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let text: Vec<u16> = std::ffi::OsStr::new(message)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: 两个宽字符串都以 NUL 结尾，MainAgent 阻塞等待用户关闭消息框；
    // 空窗口句柄表示在当前桌面显示模态错误框。
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            caption.as_ptr(),
            0x0000_0010,
        );
    }
}

fn run() -> Result<()> {
    let backend: Arc<Mutex<Option<Child>>> = Arc::new(Mutex::new(None));
    let backend_for_setup = Arc::clone(&backend);
    let startup_error: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let startup_error_for_setup = Arc::clone(&startup_error);

    let app = tauri::Builder::default()
        .runtime(tauri_runtime_wry::Wry::default())
        .setup(move |app| {
            let started = (|| -> Result<()> {
                let port = pick_free_port()?;
                let child = launch_backend(app, port)?;
                *backend_for_setup.lock().unwrap() = Some(child);

                let url: tauri::Url = format!("http://127.0.0.1:{port}/")
                    .parse()
                    .context("本地服务地址无效")?;
                let (width, height) = initial_window_size(app);
                WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url))
                    .title("CYSJ")
                    .inner_size(width, height)
                    .min_inner_size(MIN_WINDOW_WIDTH, MIN_WINDOW_HEIGHT)
                    .center()
                    .build()
                    .context("创建 CYSJ 窗口失败")?;
                Ok(())
            })();
            if let Err(err) = started {
                *startup_error_for_setup.lock().unwrap() = Some(format!("{err:#}"));
                app.handle().exit(1);
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .map_err(|err| anyhow::anyhow!("构建 Tauri 应用失败: {err}"))?;

    // Tauri 3 的 `App::run` 不会返回，退出时直接 process::exit，会跳过子进程清理；
    // 这里改用 `run_return`，并在唯一主窗口收到关闭请求时结束事件循环。
    let exit_code = app.run_return(|app_handle, event| {
        if let tauri::RunEvent::WindowEvent {
            event: tauri::WindowEvent::CloseRequested { .. },
            ..
        } = event
        {
            app_handle.exit(0);
        }
    });

    if let Some(mut child) = backend.lock().unwrap().take() {
        let _ = child.kill();
        let _ = child.wait();
    }
    if let Some(message) = startup_error.lock().unwrap().take() {
        bail!("{message}");
    }
    if exit_code != 0 {
        bail!("CYSJ 桌面壳异常退出（退出码 {exit_code}）");
    }
    Ok(())
}
