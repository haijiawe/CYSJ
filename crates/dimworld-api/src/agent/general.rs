//! 通用 Agent 的联网、文件和命令工具。
//!
//! 这些工具只在运行请求显式打开 `network` / `filesystem` / `process` 能力时
//! 才能被运行层调用；写文件和执行命令还必须打开 `allow_write` 并逐次审批。
//! 文件路径被限制在数据目录下的 `agent-workspace`，不是整块磁盘。

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use async_trait::async_trait;
use futures_util::StreamExt;
use regex::Regex;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use url::Url;

use dimworld_agent::{Tool, ToolCapability, ToolContext, ToolError, ToolPermission, ToolSpec};

#[path = "general_file_tools.rs"]
mod file_tools;
#[path = "general_html.rs"]
mod html;
#[path = "general_net.rs"]
mod net;
#[path = "general_policy.rs"]
mod policy;
#[path = "general_shell_tool.rs"]
mod shell_tool;
#[path = "general_util.rs"]
mod util;
#[path = "general_web_tools.rs"]
mod web_tools;
#[path = "general_workspace.rs"]
mod workspace;

pub(crate) use net::{ensure_public_url, public_addresses};
pub(crate) use policy::validate_command;
pub(crate) use shell_tool::{
    run_workspace_command, run_workspace_command_with_env, terminate_process_tree_blocking,
};
pub(crate) use web_tools::general_tools;
pub(crate) use workspace::Workspace;

pub(super) const SOGOU_ENDPOINT: &str = "https://www.sogou.com/web";
pub(super) const BING_ENDPOINT: &str = "https://www.bing.com/search";
pub(super) const MAX_FILE_BYTES: u64 = 1_048_576;
pub(super) const MAX_WEB_BYTES: usize = 2_000_000;
pub(super) const MAX_COMMAND_OUTPUT: usize = 20_000;
pub(super) const MAX_SEARCH_FILES: usize = 50_000;
pub(super) const MAX_SEARCH_DEPTH: usize = 32;
pub(super) const MAX_GREP_MATCHES: usize = 500;
pub(super) const MAX_GREP_LINE_CHARS: usize = 500;
pub(super) const MAX_COMMAND_CHARS: usize = 4_000;
pub(super) const AGENT_USER_AGENT: &str = "DimWorld-Agent/0.1 (+https://github.com/haijiawe/CYSJ)";

#[cfg(test)]
mod tests {
    use super::file_tools::*;
    use super::html::*;
    use super::shell_tool::*;
    use super::util::*;
    use super::workspace::*;
    use super::*;

    fn temp_workspace(name: &str) -> Workspace {
        let root = std::env::temp_dir().join(format!(
            "dimworld-agent-general-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|value| value.as_nanos())
                .unwrap_or_default()
        ));
        Workspace::new(root).expect("创建工作区")
    }

    #[tokio::test]
    #[ignore = "访问真实搜索站点，手动运行"]
    async fn live_web_search_returns_distinct_results() {
        let workspace = temp_workspace("live-search");
        let tools = general_tools(&workspace.root).expect("构造工具");
        let search = tools
            .iter()
            .find(|tool| tool.spec().name == "web.search")
            .expect("存在 web.search");
        let output = search
            .call(
                json!({"query": "宿州天气", "limit": 5}),
                &ToolContext::default(),
            )
            .await
            .expect("搜索成功");
        let results = output["results"].as_array().expect("结果数组");
        println!(
            "{}",
            serde_json::to_string_pretty(&output).unwrap_or_default()
        );
        assert!(results.len() >= 2);
        let mut titles = std::collections::HashSet::new();
        for result in results {
            assert!(titles.insert(result["title"].as_str().unwrap_or_default()));
            let url = result["url"].as_str().unwrap_or_default();
            assert!(!is_sogou_internal(url));
        }
        let _ = std::fs::remove_dir_all(&workspace.root);
    }

    #[tokio::test]
    #[ignore = "访问真实网页，手动运行"]
    async fn live_web_fetch_returns_readable_text() {
        let workspace = temp_workspace("live-fetch");
        let tools = general_tools(&workspace.root).expect("构造工具");
        let fetch = tools
            .iter()
            .find(|tool| tool.spec().name == "web.fetch")
            .expect("存在 web.fetch");
        let output = fetch
            .call(
                json!({"url": "https://example.com/", "max_chars": 2000}),
                &ToolContext::default(),
            )
            .await
            .expect("抓取成功");
        let text = output["text"].as_str().unwrap_or_default();
        assert!(text.contains("Example Domain"), "实际输出: {output}");
        let _ = std::fs::remove_dir_all(&workspace.root);
    }

    #[test]
    fn rejects_paths_outside_the_workspace() {
        let workspace = temp_workspace("paths");
        assert!(workspace.resolve("../escape.txt", true).is_err());
        assert!(workspace.resolve("..\\escape.txt", true).is_err());
        assert!(workspace.resolve("C:\\Windows\\win.ini", true).is_err());
        assert!(
            workspace
                .resolve("\\\\server\\share\\file.txt", true)
                .is_err()
        );
        assert!(workspace.resolve("nested/file.txt", true).is_ok());
        let _ = std::fs::remove_dir_all(&workspace.root);
    }

    #[test]
    fn parses_bing_rss_items() {
        let body = r#"<rss><channel>
            <item><title>宿州天气</title><link>https://example.com/weather</link>
            <description><![CDATA[<b>今天</b>晴，12℃]]></description></item>
            <item><title>第二条</title><link>https://example.com/two</link>
            <description>摘要二</description></item>
        </channel></rss>"#;
        let results = parse_rss_results(body);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0]["title"], json!("宿州天气"));
        assert_eq!(results[0]["url"], json!("https://example.com/weather"));
        assert!(results[0]["snippet"].as_str().unwrap().contains("今天"));
    }

    #[test]
    fn parses_sogou_result_links() {
        let body = r#"<a href="./id=abc&amp;url=https%3A%2F%2Fexample.com%2Fweather"><h2><span class="title__titleText_287f"><em>宿州</em>天气</span></h2></a><a href="./id=def&amp;url=https%3A%2F%2Fm.sogou.com%2Fweb%2FsearchList.jsp%3Fkeyword%3Dx"><span class="title__titleText_287f">内部搜索</span></a>"#;
        let results = parse_sogou_results(body);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0]["title"], json!("宿州天气"));
        assert_eq!(results[0]["url"], json!("https://example.com/weather"));
        assert!(is_cjk_query("宿州天气"));
        assert!(!is_cjk_query("Suzhou weather"));
    }

    #[test]
    fn strips_html_to_readable_text() {
        let text = html_to_text(
            "<html><style>bad</style><body><h1>标题</h1><p>第一段 &amp; 第二段</p></body></html>",
        );
        assert!(text.contains("标题"));
        assert!(text.contains("第一段 & 第二段"));
        assert!(!text.contains("bad"));
    }

    #[tokio::test]
    async fn blocks_private_and_local_urls() {
        for url in [
            "http://127.0.0.1/",
            "http://localhost/",
            "http://10.0.0.1/",
            "http://192.168.1.1/",
            "file:///etc/passwd",
        ] {
            let parsed = Url::parse(url).expect("URL");
            assert!(ensure_public_url(&parsed).await.is_err(), "{url} 应被拒绝");
            assert!(
                pinned_client(&parsed).await.is_err(),
                "{url} 走钉地址的客户端也必须被拒绝"
            );
        }
    }

    #[tokio::test]
    async fn file_write_then_read_roundtrip() {
        let workspace = temp_workspace("roundtrip");
        let writer = FileWriteTool {
            workspace: workspace.clone(),
        };
        let reader = FileReadTool {
            workspace: workspace.clone(),
        };
        let context = ToolContext::default();
        writer
            .call(
                json!({"path": "notes/hello.txt", "content": "你好，Agent"}),
                &context,
            )
            .await
            .expect("写入");
        let result = reader
            .call(json!({"path": "notes/hello.txt"}), &context)
            .await
            .expect("读取");
        assert_eq!(result["content"], json!("你好，Agent"));
        let _ = std::fs::remove_dir_all(&workspace.root);
    }

    #[tokio::test]
    async fn file_edit_glob_and_grep_work_together() {
        let workspace = temp_workspace("edit-glob-grep");
        let writer = FileWriteTool {
            workspace: workspace.clone(),
        };
        let editor = FileEditTool {
            workspace: workspace.clone(),
        };
        let reader = FileReadTool {
            workspace: workspace.clone(),
        };
        let glob = FileGlobTool {
            workspace: workspace.clone(),
        };
        let grep = FileGrepTool {
            workspace: workspace.clone(),
        };
        let context = ToolContext::default();
        writer
            .call(
                json!({"path": "notes/hello.txt", "content": "alpha\nbeta\nalpha\n"}),
                &context,
            )
            .await
            .expect("写入");
        let edited = editor
            .call(
                json!({"path": "notes/hello.txt", "old_string": "beta", "new_string": "BETA"}),
                &context,
            )
            .await
            .expect("编辑");
        assert_eq!(edited["replaced"], json!(1));
        let edited_all = editor
            .call(
                json!({"path": "notes/hello.txt", "old_string": "alpha", "new_string": "ALPHA", "replace_all": true}),
                &context,
            )
            .await
            .expect("全部替换");
        assert_eq!(edited_all["replaced"], json!(2));
        let read = reader
            .call(json!({"path": "notes/hello.txt"}), &context)
            .await
            .expect("读取");
        assert_eq!(read["content"], json!("ALPHA\nBETA\nALPHA\n"));
        let found = glob
            .call(json!({"pattern": "**/*.txt"}), &context)
            .await
            .expect("glob");
        assert_eq!(found["count"], json!(1));
        assert_eq!(found["matches"][0]["path"], json!("notes/hello.txt"));
        let hits = grep
            .call(json!({"query": "BETA"}), &context)
            .await
            .expect("grep");
        assert_eq!(hits["count"], json!(1));
        assert_eq!(hits["matches"][0]["line"], json!(2));
        let _ = std::fs::remove_dir_all(&workspace.root);
    }

    #[test]
    fn glob_matches_nested_and_root_files() {
        assert!(
            glob_to_regex("**/*.rs", false)
                .unwrap()
                .is_match("src/main.rs")
        );
        assert!(glob_to_regex("**/*.rs", false).unwrap().is_match("main.rs"));
        assert!(
            !glob_to_regex("**/*.rs", false)
                .unwrap()
                .is_match("src/main.ts")
        );
        assert!(
            glob_to_regex("docs/*.md", false)
                .unwrap()
                .is_match("docs/a.md")
        );
        assert!(
            !glob_to_regex("docs/*.md", false)
                .unwrap()
                .is_match("docs/sub/a.md")
        );
    }

    #[tokio::test]
    async fn general_tools_use_the_given_root_without_nesting() {
        let workspace = temp_workspace("general-root");
        std::fs::write(workspace.root.join("marker.txt"), "marker").expect("写入标记");
        let tools = general_tools(&workspace.root).expect("构造工具");
        let list = tools
            .iter()
            .find(|tool| tool.spec().name == "file.list")
            .expect("存在 file.list");
        let output = list
            .call(json!({"path": "."}), &ToolContext::default())
            .await
            .expect("列出工作区");
        let names = output["entries"]
            .as_array()
            .expect("目录项")
            .iter()
            .filter_map(|entry| entry["name"].as_str())
            .collect::<Vec<_>>();
        assert!(names.contains(&"marker.txt"), "{output}");
        let _ = std::fs::remove_dir_all(&workspace.root);
    }

    #[tokio::test]
    async fn file_move_and_delete_stay_inside_workspace() {
        let workspace = temp_workspace("move-delete");
        let writer = FileWriteTool {
            workspace: workspace.clone(),
        };
        let mover = FileMoveTool {
            workspace: workspace.clone(),
        };
        let remover = FileDeleteTool {
            workspace: workspace.clone(),
        };
        let context = ToolContext::default();
        writer
            .call(json!({"path": "tmp.txt", "content": "临时内容"}), &context)
            .await
            .expect("写入");
        let moved = mover
            .call(
                json!({"from": "tmp.txt", "to": "notes/renamed.txt"}),
                &context,
            )
            .await
            .expect("移动");
        assert_eq!(moved["to"], json!("notes/renamed.txt"));
        assert!(workspace.root.join("notes/renamed.txt").exists());
        assert!(!workspace.root.join("tmp.txt").exists());
        remover
            .call(json!({"path": "notes/renamed.txt"}), &context)
            .await
            .expect("删除");
        assert!(!workspace.root.join("notes/renamed.txt").exists());
        let _ = std::fs::remove_dir_all(&workspace.root);
    }

    #[tokio::test]
    async fn shell_runs_inside_workspace() {
        let workspace = temp_workspace("shell");
        let tool = ShellRunTool {
            workspace: workspace.clone(),
        };
        let result = tool
            .call(json!({"command": "echo dimworld"}), &ToolContext::default())
            .await
            .expect("执行");
        assert_eq!(result["exit_code"], json!(0));
        assert!(result["stdout"].as_str().unwrap().contains("dimworld"));
        let _ = std::fs::remove_dir_all(&workspace.root);
    }

    #[cfg(windows)]
    fn ping_pids() -> std::collections::BTreeSet<u32> {
        let output = std::process::Command::new("tasklist")
            .args(["/FI", "IMAGENAME eq PING.EXE", "/FO", "CSV", "/NH"])
            .output()
            .expect("tasklist");
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| line.split("\",\"").nth(1))
            .filter_map(|pid| pid.trim_matches('"').parse::<u32>().ok())
            .collect()
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn shell_timeout_kills_child_process_tree() {
        let workspace = temp_workspace("shell-timeout");
        let before = ping_pids();
        let error = run_workspace_command(&workspace, "ping -n 20 127.0.0.1", ".", 1_000)
            .await
            .expect_err("超时应返回错误");
        assert!(error.to_string().contains("超时"), "{error}");
        tokio::time::sleep(std::time::Duration::from_millis(700)).await;
        let leaked: Vec<_> = ping_pids().difference(&before).copied().collect();
        assert!(leaked.is_empty(), "超时后仍残留 ping 子进程: {leaked:?}");
        let _ = std::fs::remove_dir_all(&workspace.root);
    }

    #[test]
    fn command_guard_allows_normal_build_commands() {
        for command in [
            "cargo test --quiet",
            "cargo check --message-format=json",
            "git status --short",
            "git diff --no-ext-diff --unified=3",
            "echo dimworld",
        ] {
            validate_command(command).unwrap_or_else(|err| panic!("{command}: {err}"));
        }
    }

    #[test]
    fn command_guard_blocks_escape_paths_and_inline_code() {
        for command in [
            "type C:\\Windows\\win.ini",
            "cat /etc/passwd",
            "type ..\\secret.txt",
            "cd .. && dir",
            "echo %USERPROFILE%\\secret",
            "echo $HOME/secret",
            "echo `whoami`",
            "powershell -Command Get-ChildItem",
            "cmd /c dir",
            "python -c \"print(1)\"",
            "node -e \"require('fs')\"",
            "echo ok & powershell -EncodedCommand SQBFAFgA",
            "echo ok && cmd /c dir",
            "echo ok; sh -c whoami",
            "echo ok | powershell -Command Get-ChildItem",
            "echo ok > out.txt",
            "start powershell -Command Get-ChildItem",
            "format C:",
            "reg delete HKLM\\Software\\Test /f",
        ] {
            assert!(validate_command(command).is_err(), "{command} 应被拒绝");
        }
    }

    #[tokio::test]
    async fn shell_rejects_escape_before_spawning() {
        let workspace = temp_workspace("shell-guard");
        let tool = ShellRunTool {
            workspace: workspace.clone(),
        };
        let error = tool
            .call(
                json!({"command": "type ..\\secret.txt"}),
                &ToolContext::default(),
            )
            .await
            .expect_err("越界命令应被拒绝");
        assert!(error.to_string().contains("工作区"), "{error}");
        let _ = std::fs::remove_dir_all(&workspace.root);
    }
}
