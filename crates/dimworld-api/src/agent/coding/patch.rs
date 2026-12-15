// 从 coding/mod.rs 拆出：unified diff 解析、落盘与检查点回滚。
// 代码原样搬移；顶层条目与跨模块用到的字段放宽到 crate 内可见。

use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SearchMode {
    Symbols,
    Definition,
    References,
}

#[derive(Debug)]
pub(crate) struct PatchFile {
    pub(crate) old_path: Option<PathBuf>,
    pub(crate) new_path: Option<PathBuf>,
    pub(crate) hunks: Vec<PatchHunk>,
    pub(crate) old_no_newline: bool,
    pub(crate) new_no_newline: bool,
}

#[derive(Debug)]
pub(crate) struct PatchHunk {
    pub(crate) old_start: usize,
    pub(crate) old_count: usize,
    pub(crate) new_count: usize,
    pub(crate) lines: Vec<PatchLine>,
}

#[derive(Debug)]
pub(crate) enum PatchLine {
    Context(String),
    Add(String),
    Remove(String),
}

pub(crate) struct PatchTarget {
    pub(crate) relative: String,
    pub(crate) path: PathBuf,
    pub(crate) original: Option<String>,
    pub(crate) updated: Option<String>,
    pub(crate) status: &'static str,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct CheckpointManifest {
    pub(crate) version: u32,
    pub(crate) root: String,
    pub(crate) files: Vec<CheckpointEntry>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct CheckpointEntry {
    pub(crate) path: String,
    pub(crate) content: Option<String>,
}

pub(crate) fn parse_unified_diff(patch: &str) -> Result<Vec<PatchFile>, ToolError> {
    let patch = patch.replace("\r\n", "\n");
    let mut lines: Vec<&str> = patch.split('\n').collect();
    if lines.last() == Some(&"") {
        lines.pop();
    }
    let mut files = Vec::new();
    let mut current: Option<PatchFile> = None;
    let mut pending_old: Option<Option<PathBuf>> = None;
    let mut index = 0;

    while index < lines.len() {
        let line = lines[index];
        let next_is_new_file = line.starts_with("--- ")
            && index + 1 < lines.len()
            && lines[index + 1].starts_with("+++ ");

        if line.starts_with("diff --git ") || line.starts_with("diff --cc ") {
            if let Some(file) = current.take() {
                files.push(file);
            }
            pending_old = None;
            index += 1;
            continue;
        }

        if next_is_new_file {
            if let Some(file) = current.take() {
                files.push(file);
            }
            pending_old = Some(patch_path(line.strip_prefix("--- ").unwrap_or(line)));
            index += 1;
            continue;
        }

        if let Some(new_path_text) = line.strip_prefix("+++ ") {
            let old_path = pending_old
                .take()
                .ok_or_else(|| ToolError::InvalidArguments("+++ 前缺少 --- 文件头".into()))?;
            let new_path = patch_path(new_path_text);
            current = Some(PatchFile {
                old_path,
                new_path,
                hunks: Vec::new(),
                old_no_newline: false,
                new_no_newline: false,
            });
            index += 1;
            continue;
        }

        if line.starts_with("@@ ") {
            let file = current
                .as_mut()
                .ok_or_else(|| ToolError::InvalidArguments("hunk 前缺少文件头".into()))?;
            let mut hunk = parse_hunk_header(line)?;
            index += 1;
            while index < lines.len() {
                let hunk_line = lines[index];
                let next_file = hunk_line.starts_with("--- ")
                    && index + 1 < lines.len()
                    && lines[index + 1].starts_with("+++ ");
                if hunk_line.starts_with("@@ ")
                    || hunk_line.starts_with("diff --git ")
                    || hunk_line.starts_with("diff --cc ")
                    || next_file
                {
                    break;
                }
                if hunk_line.is_empty() {
                    if index + 1 == lines.len() {
                        break;
                    }
                    hunk.lines.push(PatchLine::Context(String::new()));
                } else {
                    let prefix = hunk_line.as_bytes()[0];
                    match prefix {
                        b' ' => hunk
                            .lines
                            .push(PatchLine::Context(hunk_line[1..].to_string())),
                        b'+' => hunk.lines.push(PatchLine::Add(hunk_line[1..].to_string())),
                        b'-' => hunk
                            .lines
                            .push(PatchLine::Remove(hunk_line[1..].to_string())),
                        b'\\' => match hunk.lines.last() {
                            Some(PatchLine::Remove(_)) => file.old_no_newline = true,
                            Some(PatchLine::Add(_)) => file.new_no_newline = true,
                            Some(PatchLine::Context(_)) | None => {
                                file.old_no_newline = true;
                                file.new_no_newline = true;
                            }
                        },
                        _ => {
                            return Err(ToolError::InvalidArguments(format!(
                                "无法识别的 diff 行: {}",
                                truncate_chars(hunk_line, 120)
                            )));
                        }
                    }
                }
                index += 1;
            }
            let old_actual = hunk
                .lines
                .iter()
                .filter(|line| !matches!(line, PatchLine::Add(_)))
                .count();
            let new_actual = hunk
                .lines
                .iter()
                .filter(|line| !matches!(line, PatchLine::Remove(_)))
                .count();
            if old_actual != hunk.old_count {
                return Err(ToolError::InvalidArguments(format!(
                    "hunk 头声明旧文件 {} 行，实际 {} 行",
                    hunk.old_count, old_actual
                )));
            }
            if new_actual != hunk.new_count {
                return Err(ToolError::InvalidArguments(format!(
                    "hunk 头声明新文件 {} 行，实际 {} 行",
                    hunk.new_count, new_actual
                )));
            }
            file.hunks.push(hunk);
            continue;
        }

        index += 1;
    }

    if let Some(file) = current.take() {
        files.push(file);
    }
    if files.is_empty() {
        return Err(ToolError::InvalidArguments(
            "patch 中没有找到 ---/+++ 文件头；请使用标准 unified diff，不要用 *** Begin Patch 格式"
                .into(),
        ));
    }
    Ok(files)
}

pub(crate) fn parse_hunk_header(line: &str) -> Result<PatchHunk, ToolError> {
    static HEADER: OnceLock<Regex> = OnceLock::new();
    let regex = HEADER.get_or_init(|| {
        Regex::new(r"^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@").expect("hunk 头正则")
    });
    let captures = regex
        .captures(line)
        .ok_or_else(|| ToolError::InvalidArguments(format!("hunk 头无效: {line}")))?;
    let old_start = captures[1]
        .parse::<usize>()
        .map_err(|_| ToolError::InvalidArguments("hunk 旧文件起始行无效".into()))?;
    let old_count = captures
        .get(2)
        .map(|value| value.as_str().parse::<usize>())
        .transpose()
        .map_err(|_| ToolError::InvalidArguments("hunk 旧文件行数无效".into()))?
        .unwrap_or(1);
    let new_count = captures
        .get(4)
        .map(|value| value.as_str().parse::<usize>())
        .transpose()
        .map_err(|_| ToolError::InvalidArguments("hunk 新文件行数无效".into()))?
        .unwrap_or(1);
    Ok(PatchHunk {
        old_start,
        old_count,
        new_count,
        lines: Vec::new(),
    })
}

pub(crate) fn patch_path(raw: &str) -> Option<PathBuf> {
    let raw = raw.trim();
    let raw = raw.trim_matches('"');
    let raw = raw.split('\t').next().unwrap_or(raw);
    if raw == "/dev/null" {
        return None;
    }
    let raw = raw
        .strip_prefix("a/")
        .or_else(|| raw.strip_prefix("b/"))
        .unwrap_or(raw);
    Some(PathBuf::from(raw.replace('\\', "/")))
}

pub(crate) fn prepare_targets(
    workspace: &Workspace,
    files: &[PatchFile],
) -> Result<Vec<PatchTarget>, ToolError> {
    let mut targets = Vec::new();
    let mut seen = HashSet::new();
    for file in files {
        let target = match (&file.old_path, &file.new_path) {
            (None, Some(new_path)) => {
                let raw = path_text(new_path);
                let path = workspace.resolve(&raw, true)?;
                if std::fs::symlink_metadata(&path).is_ok() {
                    return Err(ToolError::Failed(format!(
                        "创建文件失败：目标已存在 {}",
                        raw
                    )));
                }
                let updated = apply_hunks("", file)?;
                ensure_patch_size(&updated)?;
                PatchTarget {
                    relative: workspace.display(&path),
                    path,
                    original: None,
                    updated: Some(updated),
                    status: "created",
                }
            }
            (Some(old_path), None) => {
                let raw = path_text(old_path);
                let path = workspace.resolve_leaf(&raw)?;
                let original = read_text_file(&path)?;
                let _ = apply_hunks(&original, file)?;
                PatchTarget {
                    relative: workspace.display(&path),
                    path,
                    original: Some(original),
                    updated: None,
                    status: "deleted",
                }
            }
            (Some(old_path), Some(new_path)) => {
                if old_path != new_path {
                    return Err(ToolError::InvalidArguments(format!(
                        "暂不支持在 patch 中重命名 {} -> {}；请先修改内容，再用 file.move",
                        path_text(old_path),
                        path_text(new_path)
                    )));
                }
                let raw = path_text(old_path);
                let path = workspace.resolve_leaf(&raw)?;
                let original = read_text_file(&path)?;
                let updated = apply_hunks(&original, file)?;
                ensure_patch_size(&updated)?;
                let status = if updated == original {
                    "unchanged"
                } else {
                    "modified"
                };
                PatchTarget {
                    relative: workspace.display(&path),
                    path,
                    original: Some(original),
                    updated: Some(updated),
                    status,
                }
            }
            (None, None) => {
                return Err(ToolError::InvalidArguments(
                    "文件头的旧路径和新路径不能同时是 /dev/null".into(),
                ));
            }
        };
        if !seen.insert(target.path.clone()) {
            return Err(ToolError::InvalidArguments(format!(
                "patch 重复操作同一个文件: {}",
                target.relative
            )));
        }
        targets.push(target);
    }
    Ok(targets)
}

pub(crate) fn apply_hunks(original: &str, file: &PatchFile) -> Result<String, ToolError> {
    if file.old_no_newline && original.ends_with('\n') {
        return Err(ToolError::Failed(
            "patch 标记旧文件末尾无换行，但实际文件以换行结尾".into(),
        ));
    }
    let had_trailing_newline = original.is_empty() || original.ends_with('\n');
    let uses_crlf = original.contains("\r\n");
    let original_lines = split_text_lines(original);
    let mut output: Vec<String> = Vec::new();
    let mut cursor = 0usize;

    for (hunk_index, hunk) in file.hunks.iter().enumerate() {
        let start = if hunk.old_count == 0 {
            hunk.old_start
        } else {
            hunk.old_start.saturating_sub(1)
        };
        if start < cursor || start > original_lines.len() {
            return Err(ToolError::Failed(format!(
                "第 {} 个 hunk 起始行 {} 超出文件范围（文件 {} 行）",
                hunk_index + 1,
                hunk.old_start,
                original_lines.len()
            )));
        }
        let old_lines: Vec<&str> = hunk
            .lines
            .iter()
            .filter_map(|line| match line {
                PatchLine::Context(text) | PatchLine::Remove(text) => Some(text.as_str()),
                PatchLine::Add(_) => None,
            })
            .collect();
        if start + old_lines.len() > original_lines.len() {
            return Err(ToolError::Failed(format!(
                "第 {} 个 hunk 超出文件末尾",
                hunk_index + 1
            )));
        }
        for (offset, expected) in old_lines.iter().enumerate() {
            let actual = &original_lines[start + offset];
            if actual != expected {
                return Err(ToolError::Failed(format!(
                    "第 {} 个 hunk 上下文不匹配：第 {} 行期望 {:?}，实际 {:?}",
                    hunk_index + 1,
                    start + offset + 1,
                    expected,
                    actual
                )));
            }
        }
        output.extend(original_lines[cursor..start].iter().cloned());
        output.extend(hunk.lines.iter().filter_map(|line| match line {
            PatchLine::Context(text) | PatchLine::Add(text) => Some(text.clone()),
            PatchLine::Remove(_) => None,
        }));
        cursor = start + old_lines.len();
    }
    output.extend(original_lines[cursor..].iter().cloned());

    let trailing = !file.new_no_newline && had_trailing_newline;
    let mut text = output.join("\n");
    if trailing && !text.is_empty() {
        text.push('\n');
    }
    if uses_crlf {
        text = text.replace('\n', "\r\n");
    }
    Ok(text)
}

pub(crate) fn split_text_lines(content: &str) -> Vec<String> {
    if content.is_empty() {
        return Vec::new();
    }
    let mut lines: Vec<String> = content
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line).to_string())
        .collect();
    if content.ends_with('\n') {
        lines.pop();
    }
    lines
}

pub(crate) fn read_text_file(path: &Path) -> Result<String, ToolError> {
    let metadata = std::fs::metadata(path)
        .map_err(|err| ToolError::Failed(format!("读取文件信息失败: {err}")))?;
    if !metadata.is_file() {
        return Err(ToolError::Failed("目标不是普通文件".into()));
    }
    if metadata.len() > MAX_PATCH_FILE_BYTES {
        return Err(ToolError::Failed(format!(
            "文件超过 {}KB，file.patch 拒绝处理",
            MAX_PATCH_FILE_BYTES / 1024
        )));
    }
    let bytes =
        std::fs::read(path).map_err(|err| ToolError::Failed(format!("读取文件失败: {err}")))?;
    if bytes.contains(&0) {
        return Err(ToolError::Failed("拒绝处理二进制文件".into()));
    }
    String::from_utf8(bytes)
        .map_err(|_| ToolError::Failed("file.patch 只处理 UTF-8 文本文件".into()))
}

pub(crate) fn ensure_patch_size(content: &str) -> Result<(), ToolError> {
    if content.len() as u64 > MAX_PATCH_FILE_BYTES {
        return Err(ToolError::Failed(format!(
            "patch 结果超过 {}KB，拒绝写入",
            MAX_PATCH_FILE_BYTES / 1024
        )));
    }
    Ok(())
}

pub(crate) fn path_text(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

pub(crate) async fn apply_targets(targets: &[&PatchTarget]) -> Result<(), ToolError> {
    for target in targets {
        match &target.updated {
            Some(content) => {
                if let Some(parent) = target.path.parent() {
                    tokio::fs::create_dir_all(parent).await.map_err(|err| {
                        ToolError::Failed(format!("创建目录 {} 失败: {err}", parent.display()))
                    })?;
                }
                tokio::fs::write(&target.path, content)
                    .await
                    .map_err(|err| {
                        ToolError::Failed(format!("写入 {} 失败: {err}", target.relative))
                    })?;
            }
            None => {
                let metadata = std::fs::symlink_metadata(&target.path).map_err(|err| {
                    ToolError::Failed(format!("读取 {} 失败: {err}", target.relative))
                })?;
                if metadata.is_dir() {
                    return Err(ToolError::Failed(format!(
                        "{} 是目录，file.patch 不删除目录",
                        target.relative
                    )));
                }
                tokio::fs::remove_file(&target.path).await.map_err(|err| {
                    ToolError::Failed(format!("删除 {} 失败: {err}", target.relative))
                })?;
            }
        }
    }
    Ok(())
}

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
