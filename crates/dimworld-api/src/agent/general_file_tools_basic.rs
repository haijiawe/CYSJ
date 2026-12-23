//! 工作区文件工具的只读基础操作：列目录与读取。

use super::*;

pub(crate) struct FileListTool {
    pub(crate) workspace: Workspace,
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

pub(crate) struct FileReadTool {
    pub(crate) workspace: Workspace,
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
