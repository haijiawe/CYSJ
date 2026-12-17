//! 文件工具：列目录、读、写、改、glob、grep、删除、移动。

use super::util::*;
use super::workspace::*;
use super::*;

pub(super) struct FileListTool {
    pub(super) workspace: Workspace,
}

#[async_trait]
impl Tool for FileListTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "file.list",
            "列出 Agent 工作区内的文件和目录，不跟随符号链接。需要 filesystem 能力。",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "工作区相对目录，默认 ."},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 200, "description": "最多返回条数，默认 100"}
                }
            }),
            ToolPermission::Read,
        )
        .with_capabilities(vec![ToolCapability::Filesystem])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let raw = arguments.get("path").and_then(Value::as_str).unwrap_or(".");
        let limit = optional_usize(&arguments, "limit", 100, 200);
        let dir = self.workspace.resolve(raw, false)?;
        let metadata = tokio::fs::metadata(&dir)
            .await
            .map_err(|err| ToolError::Failed(format!("读取目录信息失败: {err}")))?;
        if !metadata.is_dir() {
            return Err(ToolError::InvalidArguments("path 不是目录".into()));
        }
        let mut reader = tokio::fs::read_dir(&dir)
            .await
            .map_err(|err| ToolError::Failed(format!("打开目录失败: {err}")))?;
        let mut entries = Vec::new();
        let mut truncated = false;
        while let Some(entry) = reader
            .next_entry()
            .await
            .map_err(|err| ToolError::Failed(format!("读取目录项失败: {err}")))?
        {
            if entries.len() >= limit {
                truncated = true;
                break;
            }
            let file_type = entry
                .file_type()
                .await
                .map_err(|err| ToolError::Failed(format!("读取文件类型失败: {err}")))?;
            let is_symlink = file_type.is_symlink();
            let metadata = entry.metadata().await.ok();
            entries.push(json!({
                "name": entry.file_name().to_string_lossy(),
                "path": self.workspace.display(&entry.path()),
                "is_dir": file_type.is_dir(),
                "is_symlink": is_symlink,
                "bytes": metadata.as_ref().filter(|_| file_type.is_file()).map(|value| value.len()),
            }));
        }
        entries.sort_by(|left, right| {
            right["is_dir"]
                .as_bool()
                .cmp(&left["is_dir"].as_bool())
                .then_with(|| left["name"].as_str().cmp(&right["name"].as_str()))
        });
        Ok(json!({
            "path": self.workspace.display(&dir),
            "count": entries.len(),
            "truncated": truncated,
            "entries": entries,
        }))
    }
}

pub(super) struct FileReadTool {
    pub(super) workspace: Workspace,
}

#[async_trait]
impl Tool for FileReadTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "file.read",
            "读取 Agent 工作区内的 UTF-8 文本文件。需要 filesystem 能力。",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "工作区相对路径"},
                    "max_chars": {"type": "integer", "minimum": 1, "maximum": 100000, "description": "最多返回多少字符，默认 20000"}
                },
                "required": ["path"]
            }),
            ToolPermission::Read,
        )
        .with_capabilities(vec![ToolCapability::Filesystem])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let raw = required_text(&arguments, "path")?;
        let max_chars = optional_usize(&arguments, "max_chars", 20_000, 100_000);
        let path = self.workspace.resolve(&raw, false)?;
        let metadata = tokio::fs::metadata(&path)
            .await
            .map_err(|err| ToolError::Failed(format!("读取文件信息失败: {err}")))?;
        if !metadata.is_file() {
            return Err(ToolError::InvalidArguments("path 不是普通文件".into()));
        }
        if metadata.len() > MAX_FILE_BYTES {
            return Err(ToolError::Failed(format!(
                "文件过大（{} 字节），最多读取 {} 字节",
                metadata.len(),
                MAX_FILE_BYTES
            )));
        }
        let bytes = tokio::fs::read(&path)
            .await
            .map_err(|err| ToolError::Failed(format!("读取文件失败: {err}")))?;
        if bytes.contains(&0) {
            return Err(ToolError::Failed("看起来是二进制文件，不按文本读取".into()));
        }
        let text = String::from_utf8(bytes)
            .map_err(|_| ToolError::Failed("文件不是 UTF-8 文本；当前只支持 UTF-8".into()))?;
        let truncated = text.chars().count() > max_chars;
        let text = text.chars().take(max_chars).collect::<String>();
        Ok(json!({
            "path": self.workspace.display(&path),
            "bytes": metadata.len(),
            "truncated": truncated,
            "content": text,
        }))
    }
}

pub(super) struct FileWriteTool {
    pub(super) workspace: Workspace,
}

#[async_trait]
impl Tool for FileWriteTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "file.write",
            "在 Agent 工作区写入 UTF-8 文本文件；写操作需要 allow_write 并逐次审批。需要 filesystem 能力。",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "工作区相对路径"},
                    "content": {"type": "string", "description": "要写入的文本，最多 1MB"},
                    "append": {"type": "boolean", "description": "是否追加，默认覆盖"}
                },
                "required": ["path", "content"]
            }),
            ToolPermission::Write,
        )
        .with_capabilities(vec![ToolCapability::Filesystem])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let raw = required_text(&arguments, "path")?;
        let content = arguments
            .get("content")
            .and_then(Value::as_str)
            .ok_or_else(|| ToolError::InvalidArguments("缺少 content".into()))?;
        if content.len() > MAX_FILE_BYTES as usize {
            return Err(ToolError::InvalidArguments("content 最多 1MB".into()));
        }
        let append = arguments
            .get("append")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let path = self.workspace.resolve(&raw, true)?;
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|err| ToolError::Failed(format!("创建目录失败: {err}")))?;
        }
        if append {
            use tokio::io::AsyncWriteExt;
            let mut file = tokio::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
                .await
                .map_err(|err| ToolError::Failed(format!("打开文件失败: {err}")))?;
            file.write_all(content.as_bytes())
                .await
                .map_err(|err| ToolError::Failed(format!("追加文件失败: {err}")))?;
        } else {
            tokio::fs::write(&path, content.as_bytes())
                .await
                .map_err(|err| ToolError::Failed(format!("写入文件失败: {err}")))?;
        }
        Ok(json!({
            "path": self.workspace.display(&path),
            "bytes": content.len(),
            "append": append,
        }))
    }
}

pub(super) struct FileEditTool {
    pub(super) workspace: Workspace,
}

#[async_trait]
impl Tool for FileEditTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "file.edit",
            "在 Agent 工作区里按精确文本替换修改 UTF-8 文件。默认只允许匹配一处；replace_all=true 才替换全部。写操作需要 allow_write 并逐次审批。需要 filesystem 能力。",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "工作区相对路径"},
                    "old_string": {"type": "string", "description": "要替换的原文，必须精确匹配"},
                    "new_string": {"type": "string", "description": "替换后的文本；传空串表示删除"},
                    "replace_all": {"type": "boolean", "description": "是否替换全部匹配，默认 false"}
                },
                "required": ["path", "old_string", "new_string"]
            }),
            ToolPermission::Write,
        )
        .with_capabilities(vec![ToolCapability::Filesystem])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let raw = required_text(&arguments, "path")?;
        let old = arguments
            .get("old_string")
            .and_then(Value::as_str)
            .ok_or_else(|| ToolError::InvalidArguments("缺少 old_string".into()))?;
        if old.is_empty() {
            return Err(ToolError::InvalidArguments("old_string 不能为空".into()));
        }
        if old.len() > MAX_FILE_BYTES as usize {
            return Err(ToolError::InvalidArguments("old_string 最多 1MB".into()));
        }
        let new = arguments
            .get("new_string")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if new.len() > MAX_FILE_BYTES as usize {
            return Err(ToolError::InvalidArguments("new_string 最多 1MB".into()));
        }
        let replace_all = arguments
            .get("replace_all")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let path = self.workspace.resolve(&raw, false)?;
        let metadata = tokio::fs::metadata(&path)
            .await
            .map_err(|err| ToolError::Failed(format!("读取文件信息失败: {err}")))?;
        if !metadata.is_file() {
            return Err(ToolError::InvalidArguments("path 不是普通文件".into()));
        }
        if metadata.len() > MAX_FILE_BYTES {
            return Err(ToolError::Failed(format!(
                "文件过大（{} 字节），最多编辑 {} 字节",
                metadata.len(),
                MAX_FILE_BYTES
            )));
        }
        let bytes = tokio::fs::read(&path)
            .await
            .map_err(|err| ToolError::Failed(format!("读取文件失败: {err}")))?;
        if bytes.contains(&0) {
            return Err(ToolError::Failed("看起来是二进制文件，不按文本编辑".into()));
        }
        let content = String::from_utf8(bytes)
            .map_err(|_| ToolError::Failed("文件不是 UTF-8 文本；当前只支持 UTF-8".into()))?;
        let matched = content.matches(old).count();
        if matched == 0 {
            return Err(ToolError::Failed(format!(
                "没有找到 old_string；文件 {} 未修改",
                raw
            )));
        }
        if matched > 1 && !replace_all {
            return Err(ToolError::Failed(format!(
                "old_string 匹配到 {matched} 处；请提供更长的原文，或设置 replace_all=true"
            )));
        }
        let updated = if replace_all {
            content.replace(old, new)
        } else {
            content.replacen(old, new, 1)
        };
        if updated.len() > MAX_FILE_BYTES as usize {
            return Err(ToolError::InvalidArguments(
                "替换后的文件超过 1MB，已拒绝写入".into(),
            ));
        }
        tokio::fs::write(&path, updated.as_bytes())
            .await
            .map_err(|err| ToolError::Failed(format!("写入文件失败: {err}")))?;
        Ok(json!({
            "path": self.workspace.display(&path),
            "matched": matched,
            "replaced": if replace_all { matched } else { 1 },
            "bytes": updated.len(),
            "replace_all": replace_all,
        }))
    }
}

pub(super) struct FileGlobTool {
    pub(super) workspace: Workspace,
}

#[async_trait]
impl Tool for FileGlobTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "file.glob",
            "按 glob 模式查找 Agent 工作区内的文件路径，支持 *、?、**，例如 **/*.rs 或 docs/*.md。需要 filesystem 能力。",
            json!({
                "type": "object",
                "properties": {
                    "pattern": {"type": "string", "description": "相对工作区的 glob，例如 **/*.rs"},
                    "path": {"type": "string", "description": "搜索起点目录，默认 ."},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 1000, "description": "最多返回条数，默认 200"},
                    "case_sensitive": {"type": "boolean", "description": "是否区分大小写，默认 false"}
                },
                "required": ["pattern"]
            }),
            ToolPermission::Read,
        )
        .with_capabilities(vec![ToolCapability::Filesystem])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let pattern = required_text(&arguments, "pattern")?;
        let raw_path = arguments.get("path").and_then(Value::as_str).unwrap_or(".");
        let limit = optional_usize(&arguments, "limit", 200, 1000);
        let case_sensitive = arguments
            .get("case_sensitive")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let root = self.workspace.resolve(raw_path, false)?;
        let metadata = tokio::fs::metadata(&root)
            .await
            .map_err(|err| ToolError::Failed(format!("读取目录信息失败: {err}")))?;
        if !metadata.is_dir() {
            return Err(ToolError::InvalidArguments("path 不是目录".into()));
        }
        let workspace = self.workspace.clone();
        let root_for_task = root.clone();
        let pattern_for_task = pattern.clone();
        let value = tokio::task::spawn_blocking(move || -> Result<Value, String> {
            let matcher =
                glob_to_regex(&pattern_for_task, case_sensitive).map_err(|err| err.to_string())?;
            let (files, mut truncated) = workspace
                .collect_files(&root_for_task, MAX_SEARCH_FILES)
                .map_err(|err| err.to_string())?;
            let mut matches = Vec::new();
            for file in files {
                let relative = workspace.display(&file);
                if !matcher.is_match(&relative) {
                    continue;
                }
                if matches.len() >= limit {
                    truncated = true;
                    break;
                }
                let bytes = std::fs::metadata(&file).map(|meta| meta.len()).unwrap_or(0);
                matches.push(json!({
                    "path": relative,
                    "is_dir": false,
                    "bytes": bytes,
                }));
            }
            Ok(json!({
                "pattern": pattern_for_task,
                "path": workspace.display(&root_for_task),
                "count": matches.len(),
                "truncated": truncated,
                "matches": matches,
            }))
        })
        .await
        .map_err(|err| ToolError::Failed(format!("glob 任务失败: {err}")))?
        .map_err(ToolError::Failed)?;
        Ok(value)
    }
}

pub(super) struct FileGrepTool {
    pub(super) workspace: Workspace,
}

#[async_trait]
impl Tool for FileGrepTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "file.grep",
            "在 Agent 工作区里递归搜索文本行，返回相对路径、行号和命中内容。默认按字面量、不区分大小写；regex=true 时按正则解释。需要 filesystem 能力。",
            json!({
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "要搜索的文本或正则"},
                    "path": {"type": "string", "description": "搜索起点目录，默认 ."},
                    "glob": {"type": "string", "description": "可选：只搜索匹配此 glob 的文件，例如 **/*.rs"},
                    "regex": {"type": "boolean", "description": "query 是否按正则解释，默认 false"},
                    "case_sensitive": {"type": "boolean", "description": "是否区分大小写，默认 false"},
                    "max_matches": {"type": "integer", "minimum": 1, "maximum": 500, "description": "最多返回多少条，默认 100"}
                },
                "required": ["query"]
            }),
            ToolPermission::Read,
        )
        .with_capabilities(vec![ToolCapability::Filesystem])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let query = required_text(&arguments, "query")?;
        if query.chars().count() > 500 {
            return Err(ToolError::InvalidArguments("query 最多 500 字".into()));
        }
        let raw_path = arguments.get("path").and_then(Value::as_str).unwrap_or(".");
        let max_matches = optional_usize(&arguments, "max_matches", 100, MAX_GREP_MATCHES);
        let case_sensitive = arguments
            .get("case_sensitive")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let use_regex = arguments
            .get("regex")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let root = self.workspace.resolve(raw_path, false)?;
        let metadata = tokio::fs::metadata(&root)
            .await
            .map_err(|err| ToolError::Failed(format!("读取目录信息失败: {err}")))?;
        if !metadata.is_dir() {
            return Err(ToolError::InvalidArguments("path 不是目录".into()));
        }
        let pattern = if use_regex {
            query.clone()
        } else {
            regex::escape(&query)
        };
        let matcher = regex::RegexBuilder::new(&pattern)
            .case_insensitive(!case_sensitive)
            .build()
            .map_err(|err| ToolError::InvalidArguments(format!("搜索表达式无效: {err}")))?;
        let glob = arguments
            .get("glob")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| glob_to_regex(value, case_sensitive))
            .transpose()?;
        let workspace = self.workspace.clone();
        let root_for_task = root.clone();
        let value = tokio::task::spawn_blocking(move || -> Result<Value, String> {
            let (files, file_truncated) = workspace
                .collect_files(&root_for_task, MAX_SEARCH_FILES)
                .map_err(|err| err.to_string())?;
            let mut matches = Vec::new();
            let mut scanned = 0usize;
            let mut truncated = file_truncated;
            for file in files {
                let relative = workspace.display(&file);
                if let Some(glob) = &glob
                    && !glob.is_match(&relative)
                {
                    continue;
                }
                let Ok(metadata) = std::fs::metadata(&file) else {
                    continue;
                };
                if metadata.len() > MAX_FILE_BYTES {
                    continue;
                }
                let Ok(bytes) = std::fs::read(&file) else {
                    continue;
                };
                if bytes.contains(&0) {
                    continue;
                }
                let Ok(content) = String::from_utf8(bytes) else {
                    continue;
                };
                scanned += 1;
                for (index, line) in content.lines().enumerate() {
                    if !matcher.is_match(line) {
                        continue;
                    }
                    if matches.len() >= max_matches {
                        truncated = true;
                        break;
                    }
                    let clipped: String =
                        line.trim_end().chars().take(MAX_GREP_LINE_CHARS).collect();
                    matches.push(json!({
                        "path": relative,
                        "line": index + 1,
                        "text": clipped,
                    }));
                }
                if matches.len() >= max_matches {
                    truncated = true;
                    break;
                }
            }
            Ok(json!({
                "query": query,
                "path": workspace.display(&root_for_task),
                "scanned": scanned,
                "count": matches.len(),
                "truncated": truncated,
                "matches": matches,
            }))
        })
        .await
        .map_err(|err| ToolError::Failed(format!("grep 任务失败: {err}")))?
        .map_err(ToolError::Failed)?;
        Ok(value)
    }
}

pub(super) struct FileDeleteTool {
    pub(super) workspace: Workspace,
}

#[async_trait]
impl Tool for FileDeleteTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "file.delete",
            "删除 Agent 工作区内的一个普通文件或空目录；不跟随符号链接，不递归删除非空目录。写操作需要 allow_write 并逐次审批。需要 filesystem 能力。",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "要删除的工作区相对路径"}
                },
                "required": ["path"]
            }),
            ToolPermission::Write,
        )
        .with_capabilities(vec![ToolCapability::Filesystem])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let raw = required_text(&arguments, "path")?;
        let path = self.workspace.resolve_leaf(&raw)?;
        let metadata = std::fs::symlink_metadata(&path)
            .map_err(|err| ToolError::Failed(format!("读取路径信息失败: {err}")))?;
        let kind = if metadata.is_dir() {
            let mut entries = tokio::fs::read_dir(&path)
                .await
                .map_err(|err| ToolError::Failed(format!("读取目录失败: {err}")))?;
            if entries
                .next_entry()
                .await
                .map_err(|err| ToolError::Failed(format!("读取目录项失败: {err}")))?
                .is_some()
            {
                return Err(ToolError::Failed(
                    "目录非空；当前只允许删除空目录，避免误删整棵项目目录".into(),
                ));
            }
            tokio::fs::remove_dir(&path)
                .await
                .map_err(|err| ToolError::Failed(format!("删除目录失败: {err}")))?;
            "dir"
        } else if metadata.is_file() {
            tokio::fs::remove_file(&path)
                .await
                .map_err(|err| ToolError::Failed(format!("删除文件失败: {err}")))?;
            "file"
        } else {
            return Err(ToolError::Denied("只允许删除普通文件或空目录".into()));
        };
        Ok(json!({
            "path": self.workspace.display(&path),
            "kind": kind,
            "removed": true,
        }))
    }
}

pub(super) struct FileMoveTool {
    pub(super) workspace: Workspace,
}

#[async_trait]
impl Tool for FileMoveTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "file.move",
            "在 Agent 工作区内移动或重命名文件/目录；目标必须不存在，不覆盖现有文件。写操作需要 allow_write 并逐次审批。需要 filesystem 能力。",
            json!({
                "type": "object",
                "properties": {
                    "from": {"type": "string", "description": "源路径，工作区相对路径"},
                    "to": {"type": "string", "description": "目标路径，工作区相对路径；不能已存在"}
                },
                "required": ["from", "to"]
            }),
            ToolPermission::Write,
        )
        .with_capabilities(vec![ToolCapability::Filesystem])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let from = required_text(&arguments, "from")?;
        let to = required_text(&arguments, "to")?;
        let source = self.workspace.resolve_leaf(&from)?;
        let relative = normalize_relative(&to)?;
        if relative.as_os_str().is_empty() {
            return Err(ToolError::Denied("不能移动到工作区根目录".into()));
        }
        let raw_target = self.workspace.root.join(relative);
        if std::fs::symlink_metadata(&raw_target).is_ok() {
            return Err(ToolError::Failed(
                "目标已存在；当前工具不覆盖现有文件".into(),
            ));
        }
        let target = self.workspace.resolve(&to, true)?;
        if let Some(parent) = target.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|err| ToolError::Failed(format!("创建目标目录失败: {err}")))?;
        }
        tokio::fs::rename(&source, &target)
            .await
            .map_err(|err| ToolError::Failed(format!("移动失败: {err}")))?;
        Ok(json!({
            "from": self.workspace.display(&source),
            "to": self.workspace.display(&target),
            "moved": true,
        }))
    }
}
