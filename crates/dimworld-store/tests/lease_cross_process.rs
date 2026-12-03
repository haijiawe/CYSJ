use std::path::{Path, PathBuf};
use std::process::Command;

use dimworld_store::Store;

fn probe(root: &Path) -> String {
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "lease_child_probe", "--nocapture"])
        .env("DIMWORLD_LEASE_PROBE_DIR", root)
        .output()
        .expect("启动租约探针进程");
    assert!(
        output.status.success(),
        "探针进程失败: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout
        .lines()
        .find_map(|line| line.strip_prefix("LEASE_RESULT="))
        .unwrap_or_else(|| panic!("探针没有输出结果: {stdout}"))
        .to_string()
}

#[test]
fn generation_lease_is_exclusive_across_processes() {
    let root: PathBuf =
        std::env::temp_dir().join(format!("dimworld-lease-proc-{}", uuid::Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let lease = store
        .try_lock_generation("chat", "a", "c")
        .unwrap()
        .expect("父进程应取得租约");
    assert_eq!(probe(&root), "locked");
    drop(lease);
    assert_eq!(probe(&root), "free");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn lease_child_probe() {
    let Some(root) = std::env::var_os("DIMWORLD_LEASE_PROBE_DIR") else {
        return;
    };
    let store = Store::new(root).unwrap();
    let locked = store
        .try_lock_generation("chat", "a", "c")
        .unwrap()
        .is_none();
    println!("LEASE_RESULT={}", if locked { "locked" } else { "free" });
}
