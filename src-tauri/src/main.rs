//! CYSJ 桌面壳（Tauri 3 预览版）。
//!
//! 壳本身只负责三件事：找一块空闲回环端口拉起 `dimworld-cli`、等健康检查通过、
//! 用 Tauri 窗口承载现有 Web 工作台；窗口关闭后再把子进程收掉。业务逻辑、数据目录、
//! 模型配置全部仍由 `dimworld-cli` 负责，避免桌面壳和 Web 服务各维护一套。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn resolve_web_dir() -> PathBuf {
    if let Some(raw) = std::env::var_os("CYSJ_WEB_DIR") {
        let path = PathBuf::from(raw);
        if path.join("index.html").is_file() {
            return path;
        }
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let mut candidates = vec![cwd.join("web")];
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("web"));
        candidates.push(dir.join("../web"));
    }
    for candidate in &candidates {
        if candidate.join("index.html").is_file() {
            return candidate.clone();
        }
    }
    cwd.join("web")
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

fn resolve_cli() -> Result<PathBuf> {
    if let Some(raw) = std::env::var_os("DIMWORLD_CLI_BIN") {
        let path = PathBuf::from(raw);
        if path.is_file() {
            return Ok(path);
        }
        bail!("DIMWORLD_CLI_BIN 指向的文件不存在: {}", path.display());
    }
    let exe = std::env::current_exe().context("无法获取桌面壳可执行文件路径")?;
    let bundled = exe.with_file_name("dimworld-cli.exe");
    if bundled.is_file() {
        return Ok(bundled);
    }
    bail!(
        "找不到 dimworld-cli.exe（期望与桌面壳同目录：{}）；请先执行 cargo build -p dimworld-cli -p dimworld-desktop",
        bundled.display()
    );
}

fn pick_free_port() -> Result<u16> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).context("无法为本地服务分配空闲端口")?;
    let port = listener.local_addr()?.port();
    drop(listener);
    Ok(port)
}

fn launch_backend(app: &tauri::App, port: u16) -> Result<Child> {
    let cli = resolve_cli()?;
    let data_dir = resolve_data_dir(app);
    let web_dir = resolve_web_dir();
    std::fs::create_dir_all(&data_dir)
        .with_context(|| format!("无法创建数据目录 {}", data_dir.display()))?;

    let mut command = Command::new(&cli);
    command
        .arg("--host")
        .arg("127.0.0.1")
        .arg("--port")
        .arg(port.to_string())
        .arg("--data-dir")
        .arg(&data_dir)
        .arg("--web-dir")
        .arg(&web_dir);
    // 桌面版默认启用 SQLite 消息库；只有排障时才用环境变量显式回退到 JSONL。
    if std::env::var("CYSJ_DESKTOP_NO_MESSAGES_DB").ok().as_deref() == Some("1") {
        command.arg("--no-messages-db");
    }
    #[cfg(windows)]
    command.creation_flags(CREATE_NO_WINDOW);

    let mut child = command
        .spawn()
        .with_context(|| format!("无法启动本地服务 {}", cli.display()))?;
    wait_for_health(&mut child, port)?;
    Ok(child)
}

fn wait_for_health(child: &mut Child, port: u16) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(45);
    while Instant::now() < deadline {
        if let Some(status) = child.try_wait().context("等待本地服务退出状态失败")? {
            bail!("本地服务提前退出（退出码 {status}）");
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
    bail!("等待本地服务健康检查超时（45 秒）");
}

fn main() -> Result<()> {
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
                WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url))
                    .title("CYSJ")
                    .inner_size(1440.0, 900.0)
                    .min_inner_size(960.0, 640.0)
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
        bail!("CYSJ 桌面壳启动失败: {message}");
    }
    if exit_code != 0 {
        bail!("CYSJ 桌面壳异常退出（退出码 {exit_code}）");
    }
    Ok(())
}
