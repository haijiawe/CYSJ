    use super::{ProcessSandbox, ProcessSandboxConfig, SandboxedChild, SandboxedCommand};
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
        let directory =
            std::env::temp_dir().join(format!("dimworld-appcontainer-test-{}", std::process::id()));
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

    #[tokio::test]
    async fn app_container_reads_existing_file_in_work_dir() {
        let directory =
            std::env::temp_dir().join(format!("dimworld-appcontainer-read-{}", std::process::id()));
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
        let directory =
            std::env::temp_dir().join(format!("dimworld-appcontainer-exe-{}", std::process::id()));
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
        stdout
            .read_to_string(&mut text)
            .await
            .expect("读取 exe 输出");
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
        stdout
            .read_to_string(&mut text)
            .await
            .expect("读取外部文件输出");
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
        stdout
            .read_to_string(&mut text)
            .await
            .expect("读取 exe 输出");
        assert!(!text.trim().is_empty(), "工作目录外的 exe 应正常执行");
        drop(child);
        let _ = std::fs::remove_dir_all(&bin);
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[tokio::test]
    async fn app_container_network_blocked_by_default() {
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
            !local_connection_within(&listener, Duration::from_millis(800)).await,
            "未授予网络能力时不应连接成功"
        );
        drop(child);
        let _ = std::fs::remove_dir_all(&directory);
    }

    async fn local_connection_within(listener: &std::net::TcpListener, timeout: Duration) -> bool {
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
        std::fs::write(
            directory.join("hello.cmd"),
            "@echo off\r\necho batch-ok\r\n",
        )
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
