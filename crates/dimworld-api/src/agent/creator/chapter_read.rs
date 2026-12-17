//! 章节读取工具。

use super::helpers::*;
use super::*;

pub(super) struct ChapterReadTool {
    pub(super) store: Store,
}

pub(super) fn project_chapters(project: &Value) -> Vec<Value> {
    project
        .get("chapters")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

#[async_trait]
impl Tool for ChapterReadTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "chapter.read",
            "读取小说项目：不传 project_id 时列出项目摘要；传入时返回章节元数据、项目大纲和可选草稿。只读。",
            json!({
                "type": "object",
                "properties": {
                    "project_id": {"type": "string", "description": "小说项目 id；省略时列出项目"},
                    "include_draft": {"type": "boolean", "description": "是否附带 draft，默认 false"},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 50}
                }
            }),
            ToolPermission::Read,
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        let Some(project_id) = optional_text(&arguments, "project_id") else {
            let limit = arguments
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(20)
                .clamp(1, 50) as usize;
            let projects = self
                .store
                .list_novel_projects()
                .map_err(|err| ToolError::Failed(err.to_string()))?;
            let items: Vec<Value> = projects
                .into_iter()
                .take(limit)
                .map(|project| {
                    json!({
                        "id": project.get("id").cloned().unwrap_or(Value::Null),
                        "title": project.get("title").cloned().unwrap_or(Value::Null),
                        "adopted_world": project.get("adopted_world").cloned().unwrap_or(Value::Null),
                        "chapter_count": project_chapters(&project).len(),
                        "updated_at_ms": project.get("updated_at_ms").cloned().unwrap_or(Value::Null)
                    })
                })
                .collect();
            return Ok(json!({"count": items.len(), "projects": items}));
        };
        let project = self
            .store
            .load_novel_project(&project_id)
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        let include_draft = optional_bool(&arguments, "include_draft", false);
        let draft = project.get("draft").cloned().unwrap_or(Value::Null);
        Ok(json!({
            "project_id": project_id,
            "title": project.get("title").cloned().unwrap_or(Value::Null),
            "adopted_world": project.get("adopted_world").cloned().unwrap_or(Value::Null),
            "chapters": project_chapters(&project),
            "outline": draft.get("outline").cloned().unwrap_or(Value::Null),
            "draft_world": draft.pointer("/world/book_name").cloned().unwrap_or(Value::Null),
            "scene_count": draft.get("scenes").and_then(Value::as_array).map(Vec::len).unwrap_or(0),
            "character_count": draft.get("characters").and_then(Value::as_array).map(Vec::len).unwrap_or(0),
            "updated_at_ms": project.get("updated_at_ms").cloned().unwrap_or(Value::Null),
            "draft": if include_draft { draft } else { Value::Null },
            "context": {"actor_id": context.actor_id, "chat_id": context.chat_id}
        }))
    }
}
