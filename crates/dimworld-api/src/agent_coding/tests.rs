
use super::*;

fn temp_workspace(name: &str) -> Workspace {
    let root = std::env::temp_dir().join(format!(
        "dimworld-agent-coding-{name}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|value| value.as_nanos())
            .unwrap_or_default()
    ));
    Workspace::new(root).expect("创建工作区")
}

fn patch_tool(workspace: &Workspace) -> FilePatchTool {
    FilePatchTool {
        workspace: workspace.clone(),
    }
}

#[tokio::test]
async fn patch_edits_multiple_files_and_rolls_back() {
    let workspace = temp_workspace("multi");
    std::fs::write(workspace.root.join("a.txt"), "one\ntwo\nthree\n").unwrap();
    std::fs::write(workspace.root.join("b.txt"), "alpha\n").unwrap();
    let patch = "\
--- a/a.txt
+++ b/a.txt
@@ -1,3 +1,4 @@
 one
+inserted
 two
 three
--- a/b.txt
+++ b/b.txt
@@ -1 +1 @@
-alpha
+beta
";
    let output = patch_tool(&workspace)
        .call(json!({"patch": patch}), &ToolContext::default())
        .await
        .expect("patch 成功");
    assert_eq!(
        std::fs::read_to_string(workspace.root.join("a.txt")).unwrap(),
        "one\ninserted\ntwo\nthree\n"
    );
    assert_eq!(
        std::fs::read_to_string(workspace.root.join("b.txt")).unwrap(),
        "beta\n"
    );
    assert_eq!(output["modified"], 2);
    let checkpoint = output["checkpoint"].as_str().expect("checkpoint");
    FileRollbackTool {
        workspace: workspace.clone(),
    }
    .call(json!({"checkpoint": checkpoint}), &ToolContext::default())
    .await
    .expect("回滚成功");
    assert_eq!(
        std::fs::read_to_string(workspace.root.join("a.txt")).unwrap(),
        "one\ntwo\nthree\n"
    );
    assert_eq!(
        std::fs::read_to_string(workspace.root.join("b.txt")).unwrap(),
        "alpha\n"
    );
    let _ = std::fs::remove_dir_all(&workspace.root);
}

#[tokio::test]
async fn patch_rejects_bad_hunk_without_writing() {
    let workspace = temp_workspace("bad-hunk");
    std::fs::write(workspace.root.join("a.txt"), "one\ntwo\n").unwrap();
    let patch = "\
--- a/a.txt
+++ b/a.txt
@@ -1 +1 @@
-wrong
+changed
";
    let error = patch_tool(&workspace)
        .call(json!({"patch": patch}), &ToolContext::default())
        .await
        .expect_err("旧行不匹配应失败");
    assert!(error.to_string().contains("上下文不匹配"), "{error}");
    assert_eq!(
        std::fs::read_to_string(workspace.root.join("a.txt")).unwrap(),
        "one\ntwo\n"
    );
    let _ = std::fs::remove_dir_all(&workspace.root);
}

#[tokio::test]
async fn patch_creates_and_deletes_files() {
    let workspace = temp_workspace("create-delete");
    std::fs::write(workspace.root.join("old.txt"), "old\n").unwrap();
    let patch = "\
--- /dev/null
+++ b/new.txt
@@ -0,0 +1,2 @@
+hello
+world
--- a/old.txt
+++ /dev/null
@@ -1 +0,0 @@
-old
";
    let output = patch_tool(&workspace)
        .call(json!({"patch": patch}), &ToolContext::default())
        .await
        .expect("patch 成功");
    assert_eq!(output["created"], 1);
    assert_eq!(output["deleted"], 1);
    assert_eq!(
        std::fs::read_to_string(workspace.root.join("new.txt")).unwrap(),
        "hello\nworld\n"
    );
    assert!(!workspace.root.join("old.txt").exists());
    let checkpoint = output["checkpoint"].as_str().expect("checkpoint");
    FileRollbackTool {
        workspace: workspace.clone(),
    }
    .call(json!({"checkpoint": checkpoint}), &ToolContext::default())
    .await
    .expect("回滚成功");
    assert!(!workspace.root.join("new.txt").exists());
    assert_eq!(
        std::fs::read_to_string(workspace.root.join("old.txt")).unwrap(),
        "old\n"
    );
    let _ = std::fs::remove_dir_all(&workspace.root);
}

#[tokio::test]
async fn patch_preserves_crlf_and_missing_final_newline() {
    let workspace = temp_workspace("line-endings");
    std::fs::write(workspace.root.join("a.txt"), "one\r\ntwo\r\n").unwrap();
    std::fs::write(workspace.root.join("b.txt"), "old").unwrap();
    let patch = "\
--- a/a.txt
+++ b/a.txt
@@ -1,2 +1,2 @@
 one
-two
+three
--- a/b.txt
+++ b/b.txt
@@ -1 +1 @@
-old
\\ No newline at end of file
+new
\\ No newline at end of file
";
    patch_tool(&workspace)
        .call(json!({"patch": patch}), &ToolContext::default())
        .await
        .expect("patch 成功");
    assert_eq!(
        std::fs::read(workspace.root.join("a.txt")).unwrap(),
        b"one\r\nthree\r\n"
    );
    assert_eq!(std::fs::read(workspace.root.join("b.txt")).unwrap(), b"new");
    let _ = std::fs::remove_dir_all(&workspace.root);
}

#[test]
fn parses_failed_test_output_with_location() {
    let workspace = temp_workspace("test-report");
    let stdout = "\
running 2 tests
test tests::passes ... ok
tests::fails --- FAILED

failures:

---- tests::fails stdout ----
thread 'tests::fails' panicked at src/lib.rs:12:5:
assertion `left == right` failed
  left: 1
 right: 2
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace

failures:
    tests::fails

test result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
";
    let report = parse_test_output(stdout, "", &workspace, &workspace.root);
    assert_eq!(report.passed, 1);
    assert_eq!(report.failed, 1);
    assert_eq!(report.failed_tests.len(), 1);
    assert_eq!(report.failed_tests[0]["name"], "tests::fails");
    assert_eq!(report.failed_tests[0]["file"], "src/lib.rs");
    assert_eq!(report.failed_tests[0]["line"], 12);
    assert_eq!(report.failed_tests[0]["column"], 5);
    assert!(
        report.failed_tests[0]["message"]
            .as_str()
            .unwrap()
            .contains("assertion")
    );
    let _ = std::fs::remove_dir_all(&workspace.root);
}

#[tokio::test]
async fn code_search_finds_definitions_and_references() {
    let workspace = temp_workspace("search");
    let source = workspace.root.join("src");
    std::fs::create_dir_all(&source).unwrap();
    std::fs::write(
        source.join("lib.rs"),
        "pub fn target() {}\nfn caller() { target(); }\n",
    )
    .unwrap();
    let tool = CodeSearchTool {
        workspace: workspace.clone(),
    };
    let definition = tool
        .call(
            json!({"mode": "definition", "query": "target"}),
            &ToolContext::default(),
        )
        .await
        .expect("定义检索");
    assert_eq!(definition["count"], 1);
    assert_eq!(definition["matches"][0]["path"], "src/lib.rs");
    let references = tool
        .call(
            json!({"mode": "references", "query": "target"}),
            &ToolContext::default(),
        )
        .await
        .expect("引用检索");
    assert_eq!(references["count"], 2);
    let _ = std::fs::remove_dir_all(&workspace.root);
}

#[test]
fn rust_code_index_parses_impl_methods_and_use() {
    let source = r#"
use serde::Serialize;

pub struct Demo {
    value: i32,
}

impl Demo {
    pub fn new(value: i32) -> Self {
        Self { value }
    }

    fn value(&self) -> i32 {
        self.value
    }
}
"#;
    let outline = parse_rust_outline(source).expect("Rust AST 应可解析");
    assert_eq!(outline.language, "rust");
    assert!(outline.parsed);
    assert!(
        outline
            .imports
            .iter()
            .any(|item| item.module.contains("serde"))
    );
    let demo = outline
        .symbols
        .iter()
        .find(|symbol| symbol.name == "Demo")
        .expect("struct Demo");
    assert_eq!(demo.kind, "struct");
    let new = outline
        .symbols
        .iter()
        .find(|symbol| symbol.name == "new")
        .expect("impl method new");
    assert_eq!(new.kind, "method");
    assert_eq!(new.container.as_deref(), Some("Demo"));
    assert!(new.line > 0, "span-locations 应给出真实行号");
}

#[tokio::test]
async fn code_index_builds_a_cross_language_repo_map() {
    let workspace = temp_workspace("index");
    let source = workspace.root.join("src");
    std::fs::create_dir_all(&source).unwrap();
    std::fs::create_dir_all(workspace.root.join("web")).unwrap();
    std::fs::write(
        source.join("lib.rs"),
        "pub fn work() {}\npub struct Runner;\nimpl Runner { pub fn run(&self) {} }\n",
    )
    .unwrap();
    std::fs::write(
        workspace.root.join("web/app.ts"),
        "import { x } from \"./x\";\nexport class App {\n  run(): void {}\n}\n",
    )
    .unwrap();
    let tool = CodeIndexTool {
        workspace: workspace.clone(),
    };
    let output = tool
        .call(json!({"mode": "map"}), &ToolContext::default())
        .await
        .expect("构建索引");
    assert_eq!(output["files"], 2);
    assert_eq!(output["languages"]["rust"], 1);
    assert_eq!(output["languages"]["typescript"], 1);
    let map = output["map"].as_str().expect("仓库地图");
    assert!(map.contains("src/lib.rs"), "{map}");
    assert!(map.contains("Runner::run"), "{map}");
    assert!(map.contains("App::run"), "{map}");
    let _ = std::fs::remove_dir_all(&workspace.root);
}

#[test]
fn parses_git_status_entries() {
    let (branch, entries) = parse_git_status(
        "## main...origin/main\n M src/lib.rs\n?? notes.md\nR  old.rs -> new.rs\n",
    );
    assert_eq!(branch.as_deref(), Some("main...origin/main"));
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0]["status"], "M");
    assert_eq!(entries[0]["path"], "src/lib.rs");
    assert_eq!(entries[2]["status"], "R");
}

#[tokio::test]
async fn git_tools_read_a_real_repository() {
    let workspace = temp_workspace("git");
    let run_git = |args: &[&str]| {
        let output = std::process::Command::new("git")
            .args(args)
            .current_dir(&workspace.root)
            .output()
            .expect("执行 git");
        assert!(
            output.status.success(),
            "git {:?} 失败：{}",
            args,
            String::from_utf8_lossy(&output.stderr)
        );
        output
    };
    run_git(&["init", "-q"]);
    run_git(&["config", "user.email", "agent@example.com"]);
    run_git(&["config", "user.name", "Agent Test"]);
    std::fs::write(workspace.root.join("hello.txt"), "old\n").unwrap();
    run_git(&["add", "hello.txt"]);
    run_git(&["commit", "-q", "-m", "init"]);
    std::fs::write(workspace.root.join("hello.txt"), "new\n").unwrap();

    let status = GitStatusTool {
        workspace: workspace.clone(),
    }
    .call(json!({}), &ToolContext::default())
    .await
    .expect("git status");
    assert_eq!(status["clean"], false);
    assert!(
        status["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["path"] == "hello.txt")
    );

    let diff = GitDiffTool {
        workspace: workspace.clone(),
    }
    .call(json!({"path": "hello.txt"}), &ToolContext::default())
    .await
    .expect("git diff");
    assert!(diff["diff"].as_str().unwrap().contains("+new"));

    let log = GitLogTool {
        workspace: workspace.clone(),
    }
    .call(json!({"limit": 5}), &ToolContext::default())
    .await
    .expect("git log");
    assert_eq!(log["commits"].as_array().unwrap().len(), 1);
    assert!(
        log["commits"][0]["title"]
            .as_str()
            .unwrap()
            .contains("init")
    );
    let _ = std::fs::remove_dir_all(&workspace.root);
}

#[test]
fn compiler_diagnostics_parse_cargo_json() {
    let line = r#"{"reason":"compiler-message","message":{"level":"error","code":{"code":"E0308"},"message":"mismatched types","spans":[{"file_name":"src/main.rs","line_start":3,"line_end":3,"column_start":9,"column_end":10,"is_primary":true}],"children":[{"message":"expected i32"}]}}"#;
    let parsed = parse_compiler_diagnostics(
        line,
        &Workspace {
            root: PathBuf::from("C:/work"),
        },
        Path::new("C:/work"),
    );
    assert_eq!(parsed.diagnostics.len(), 1);
    assert_eq!(parsed.diagnostics[0]["code"], "E0308");
    assert_eq!(parsed.diagnostics[0]["line"], 3);
    assert_eq!(parsed.diagnostics[0]["file"], "src/main.rs");
}
