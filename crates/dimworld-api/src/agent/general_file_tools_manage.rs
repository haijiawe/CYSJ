//! 工作区文件工具：删除与移动。

use super::*;

pub(crate) struct FileDeleteTool {
    pub(crate) workspace: Workspace,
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

pub(crate) struct FileMoveTool {
    pub(crate) workspace: Workspace,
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
