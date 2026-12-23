//! 代码补丁应用前的检查点创建、加载与恢复。

use super::*;

pub(crate) fn checkpoint_root(workspace: &Workspace) -> PathBuf {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    workspace.root.hash(&mut hasher);
    std::env::temp_dir()
        .join("dimworld-agent-checkpoints")
        .join(format!("{:016x}", hasher.finish()))
}

pub(crate) fn create_checkpoint(
    workspace: &Workspace,
    targets: &[&PatchTarget],
) -> Result<String, ToolError> {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_nanos())
        .unwrap_or_default();
    let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let id = format!("{}-{}-{}", std::process::id(), timestamp, sequence);
    let dir = checkpoint_root(workspace).join(&id);
    std::fs::create_dir_all(&dir)
        .map_err(|err| ToolError::Failed(format!("创建 checkpoint 目录失败: {err}")))?;
    restrict_checkpoint_permissions(&dir, true);
    let manifest = CheckpointManifest {
        version: 1,
        root: workspace.root.to_string_lossy().to_string(),
        files: targets
            .iter()
            .map(|target| CheckpointEntry {
                path: target.relative.clone(),
                content: target.original.clone(),
            })
            .collect(),
    };
    let bytes = serde_json::to_vec_pretty(&manifest)
        .map_err(|err| ToolError::Failed(format!("序列化 checkpoint 失败: {err}")))?;
    if let Err(error) = std::fs::write(dir.join("manifest.json"), bytes) {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(ToolError::Failed(format!("写入 checkpoint 失败: {error}")));
    }
    restrict_checkpoint_permissions(&dir.join("manifest.json"), false);
    Ok(id)
}

#[cfg(unix)]
pub(crate) fn restrict_checkpoint_permissions(path: &Path, directory: bool) {
    use std::os::unix::fs::PermissionsExt;
    let mode = if directory { 0o700 } else { 0o600 };
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
}

#[cfg(not(unix))]
pub(crate) fn restrict_checkpoint_permissions(_path: &Path, _directory: bool) {}

pub(crate) fn load_checkpoint(
    workspace: &Workspace,
    checkpoint: &str,
) -> Result<CheckpointManifest, ToolError> {
    if checkpoint.is_empty()
        || checkpoint.len() > 128
        || !checkpoint
            .chars()
            .all(|value| value.is_ascii_alphanumeric() || value == '-' || value == '_')
    {
        return Err(ToolError::InvalidArguments("checkpoint id 无效".into()));
    }
    let dir = checkpoint_root(workspace).join(checkpoint);
    let bytes = std::fs::read(dir.join("manifest.json"))
        .map_err(|err| ToolError::Failed(format!("checkpoint 不存在或不可读: {err}")))?;
    let manifest: CheckpointManifest = serde_json::from_slice(&bytes)
        .map_err(|err| ToolError::Failed(format!("checkpoint 内容损坏: {err}")))?;
    if manifest.version != 1 {
        return Err(ToolError::Failed("不支持的 checkpoint 版本".into()));
    }
    if manifest.root != workspace.root.to_string_lossy() {
        return Err(ToolError::Denied("checkpoint 不属于当前工作区".into()));
    }
    Ok(manifest)
}

pub(crate) fn restore_checkpoint(
    workspace: &Workspace,
    checkpoint: &str,
) -> Result<usize, ToolError> {
    let manifest = load_checkpoint(workspace, checkpoint)?;
    let mut restored = 0;
    for entry in &manifest.files {
        let target = workspace.resolve(&entry.path, true)?;
        match &entry.content {
            Some(content) => {
                if let Ok(metadata) = std::fs::symlink_metadata(&target)
                    && metadata.file_type().is_symlink()
                {
                    return Err(ToolError::Denied(format!(
                        "{} 已变成符号链接，拒绝恢复写入",
                        entry.path
                    )));
                }
                if let Some(parent) = target.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|err| ToolError::Failed(format!("恢复时创建目录失败: {err}")))?;
                }
                std::fs::write(&target, content)
                    .map_err(|err| ToolError::Failed(format!("恢复 {} 失败: {err}", entry.path)))?;
            }
            None => {
                let Ok(metadata) = std::fs::symlink_metadata(&target) else {
                    continue;
                };
                if metadata.is_dir() {
                    return Err(ToolError::Failed(format!(
                        "{} 已被改成目录，无法删除",
                        entry.path
                    )));
                }
                std::fs::remove_file(&target)
                    .map_err(|err| ToolError::Failed(format!("删除 {} 失败: {err}", entry.path)))?;
            }
        }
        restored += 1;
    }
    Ok(restored)
}
