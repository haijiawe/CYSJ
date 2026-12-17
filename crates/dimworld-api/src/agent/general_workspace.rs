//! 工作区路径约束、目录遍历与 glob 匹配。

use super::*;

#[derive(Clone)]
pub(crate) struct Workspace {
    pub(crate) root: PathBuf,
}

impl Workspace {
    pub(crate) fn new(root: PathBuf) -> Result<Self, String> {
        std::fs::create_dir_all(&root)
            .map_err(|err| format!("创建 Agent 工作区失败 {}: {err}", root.display()))?;
        let root = std::fs::canonicalize(&root)
            .map_err(|err| format!("解析 Agent 工作区失败 {}: {err}", root.display()))?;
        Ok(Self { root })
    }

    pub(crate) fn resolve(&self, raw: &str, allow_missing: bool) -> Result<PathBuf, ToolError> {
        let relative = normalize_relative(raw)?;
        let candidate = self.root.join(relative);
        if candidate.exists() {
            let canonical = std::fs::canonicalize(&candidate)
                .map_err(|err| ToolError::Failed(format!("解析路径失败: {err}")))?;
            if !canonical.starts_with(&self.root) {
                return Err(ToolError::Denied("路径超出 Agent 工作区".into()));
            }
            return Ok(canonical);
        }
        if !allow_missing {
            return Err(ToolError::Failed(format!("路径不存在: {}", raw.trim())));
        }
        let mut ancestor = candidate
            .parent()
            .ok_or_else(|| ToolError::InvalidArguments("路径没有父目录".into()))?;
        while !ancestor.exists() {
            ancestor = ancestor
                .parent()
                .ok_or_else(|| ToolError::Denied("路径超出 Agent 工作区".into()))?;
        }
        let canonical = std::fs::canonicalize(ancestor)
            .map_err(|err| ToolError::Failed(format!("解析父目录失败: {err}")))?;
        if !canonical.starts_with(&self.root) {
            return Err(ToolError::Denied("路径超出 Agent 工作区".into()));
        }
        let tail = candidate
            .strip_prefix(ancestor)
            .map_err(|_| ToolError::Failed("无法计算工作区相对路径".into()))?;
        Ok(canonical.join(tail))
    }

    pub(crate) fn display(&self, path: &Path) -> String {
        path.strip_prefix(&self.root)
            .unwrap_or(path)
            .components()
            .filter_map(|component| match component {
                Component::Normal(value) => Some(value.to_string_lossy().to_string()),
                Component::CurDir => None,
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("/")
    }

    /// 收集目录下的普通文件，供 glob / grep 使用。只做只读遍历：
    /// 不跟随符号链接，跳过 .git、target、node_modules 等重型目录。
    pub(crate) fn collect_files(
        &self,
        start: &Path,
        limit: usize,
    ) -> Result<(Vec<PathBuf>, bool), ToolError> {
        let mut files = Vec::new();
        let mut truncated = false;
        let mut stack = vec![(start.to_path_buf(), 0usize)];
        while let Some((dir, depth)) = stack.pop() {
            if depth > MAX_SEARCH_DEPTH {
                continue;
            }
            let entries = match std::fs::read_dir(&dir) {
                Ok(entries) => entries,
                Err(_) => continue,
            };
            let mut paths = Vec::new();
            for entry in entries.flatten() {
                paths.push(entry.path());
            }
            paths.sort();
            for path in paths {
                let Ok(file_type) = std::fs::symlink_metadata(&path).map(|meta| meta.file_type())
                else {
                    continue;
                };
                if file_type.is_symlink() {
                    continue;
                }
                if file_type.is_dir() {
                    let name = path
                        .file_name()
                        .map(|name| name.to_string_lossy().to_string())
                        .unwrap_or_default();
                    if !should_skip_dir(&name) {
                        stack.push((path, depth + 1));
                    }
                    continue;
                }
                if !file_type.is_file() {
                    continue;
                }
                if files.len() >= limit {
                    truncated = true;
                    break;
                }
                files.push(path);
            }
            if truncated {
                break;
            }
        }
        Ok((files, truncated))
    }

    /// 解析一个已存在的叶子路径，不跟随最后一级符号链接。
    /// 删除/移动必须用这个入口，避免把“删除链接”变成“删除链接指向的目标”。
    pub(crate) fn resolve_leaf(&self, raw: &str) -> Result<PathBuf, ToolError> {
        let relative = normalize_relative(raw)?;
        if relative.as_os_str().is_empty() {
            return Err(ToolError::Denied("不能操作工作区根目录".into()));
        }
        let candidate = self.root.join(relative);
        let parent = candidate
            .parent()
            .ok_or_else(|| ToolError::InvalidArguments("路径没有父目录".into()))?;
        let parent = std::fs::canonicalize(parent)
            .map_err(|err| ToolError::Failed(format!("解析父目录失败: {err}")))?;
        if !parent.starts_with(&self.root) {
            return Err(ToolError::Denied("路径超出 Agent 工作区".into()));
        }
        let name = candidate
            .file_name()
            .ok_or_else(|| ToolError::InvalidArguments("路径没有文件名".into()))?;
        let path = parent.join(name);
        let metadata = std::fs::symlink_metadata(&path)
            .map_err(|err| ToolError::Failed(format!("路径不存在或无法访问: {err}")))?;
        if metadata.file_type().is_symlink() {
            return Err(ToolError::Denied("不允许操作符号链接".into()));
        }
        Ok(path)
    }
}

pub(super) fn should_skip_dir(name: &str) -> bool {
    matches!(
        name,
        ".git"
            | ".hg"
            | ".svn"
            | "target"
            | "node_modules"
            | "dist"
            | "build"
            | ".venv"
            | "venv"
            | "__pycache__"
            | ".next"
            | ".turbo"
    )
}

/// 只支持常用 glob：`*`、`?`、`**`，`**/` 可以匹配零层或多层目录。
pub(super) fn glob_to_regex(pattern: &str, case_sensitive: bool) -> Result<Regex, ToolError> {
    let pattern = pattern.trim().replace('\\', "/");
    let pattern = pattern.trim_start_matches("./");
    if pattern.is_empty() {
        return Err(ToolError::InvalidArguments("glob 不能为空".into()));
    }
    let chars: Vec<char> = pattern.chars().collect();
    let mut regex = String::from("^");
    let mut index = 0;
    while index < chars.len() {
        match chars[index] {
            '*' if index + 1 < chars.len() && chars[index + 1] == '*' => {
                if index + 2 < chars.len() && chars[index + 2] == '/' {
                    regex.push_str("(?:.*/)?");
                    index += 3;
                } else {
                    regex.push_str(".*");
                    index += 2;
                }
            }
            '*' => {
                regex.push_str("[^/]*");
                index += 1;
            }
            '?' => {
                regex.push_str("[^/]");
                index += 1;
            }
            value => {
                regex.push_str(&regex::escape(&value.to_string()));
                index += 1;
            }
        }
    }
    regex.push('$');
    regex::RegexBuilder::new(&regex)
        .case_insensitive(!case_sensitive)
        .build()
        .map_err(|err| ToolError::InvalidArguments(format!("glob 无效: {err}")))
}

pub(super) fn normalize_relative(raw: &str) -> Result<PathBuf, ToolError> {
    let raw = raw.trim();
    let raw = if raw.is_empty() { "." } else { raw };
    // 工具协议跨平台：Windows 风格盘符/UNC 路径在 Unix 上也不会被当成普通文件名，
    // 反斜杠分隔的 `..` 同样按越界处理。
    let bytes = raw.as_bytes();
    if raw.starts_with('/')
        || raw.starts_with('\\')
        || (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
        || raw.split(['/', '\\']).any(|part| part == "..")
    {
        return Err(ToolError::Denied("只允许 Agent 工作区内的相对路径".into()));
    }
    let mut output = PathBuf::new();
    for component in Path::new(raw).components() {
        match component {
            Component::Normal(value) => output.push(value),
            Component::CurDir => {}
            Component::ParentDir => {
                return Err(ToolError::Denied("不允许使用 .. 跳出 Agent 工作区".into()));
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(ToolError::Denied("只允许 Agent 工作区内的相对路径".into()));
            }
        }
    }
    Ok(output)
}
