//! 章节补丁工具。

use super::chapter_read::project_chapters;
use super::helpers::*;
use super::*;

pub(super) struct ChapterPatchTool {
    pub(super) store: Store,
}

#[async_trait]
impl Tool for ChapterPatchTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "chapter.patch",
            "修改小说项目某章的元数据（title/world/starter/scene_ids），支持 dry_run 和 expected_updated_at_ms 并发校验。章节正文不在项目 JSON 的 chapters 里，不要用它伪造正文。写操作需要审批。",
            json!({
                "type": "object",
                "properties": {
                    "project_id": {"type": "string"},
                    "chapter_index": {"type": "integer", "minimum": 0},
                    "patch": {
                        "type": "object",
                        "properties": {
                            "title": {"type": "string"},
                            "world": {"type": "string"},
                            "starter": {},
                            "scene_ids": {"type": "array", "items": {"type": "string"}}
                        },
                        "additionalProperties": false
                    },
                    "expected_updated_at_ms": {"type": "integer", "minimum": 0},
                    "dry_run": {"type": "boolean"}
                },
                "required": ["project_id", "chapter_index", "patch"]
            }),
            ToolPermission::Write,
        )
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let project_id = required_text(&arguments, "project_id")?;
        let chapter_index = arguments
            .get("chapter_index")
            .and_then(Value::as_u64)
            .ok_or_else(|| ToolError::InvalidArguments("chapter_index 必须是非负整数".into()))?;
        let patch = required_object(&arguments, "patch")?;
        if patch.is_empty() {
            return Err(ToolError::InvalidArguments("patch 不能为空".into()));
        }
        let dry_run = optional_bool(&arguments, "dry_run", false);
        let mut project = self
            .store
            .load_novel_project(&project_id)
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        if let Some(expected) = arguments
            .get("expected_updated_at_ms")
            .and_then(Value::as_u64)
        {
            let actual = project
                .get("updated_at_ms")
                .and_then(Value::as_u64)
                .unwrap_or_default();
            if expected != actual {
                return Err(ToolError::Failed(format!(
                    "项目已变化：expected_updated_at_ms={expected}，实际={actual}"
                )));
            }
        }
        let mut chapters = project_chapters(&project);
        let position = chapters
            .iter()
            .position(|chapter| chapter.get("index").and_then(Value::as_u64) == Some(chapter_index))
            .ok_or_else(|| ToolError::InvalidArguments(format!("第 {chapter_index} 章不存在")))?;
        let before = chapters[position].clone();
        let mut chapter = before.clone();
        for (key, value) in patch {
            match key.as_str() {
                "title" | "world" => {
                    let text = value.as_str().ok_or_else(|| {
                        ToolError::InvalidArguments(format!("{key} 必须是字符串"))
                    })?;
                    chapter[key.as_str()] = json!(text);
                }
                "scene_ids" => {
                    chapter[key.as_str()] = json!(string_list(value, key)?);
                }
                "starter" => {
                    if !value.is_object() && !value.is_null() {
                        return Err(ToolError::InvalidArguments(
                            "starter 必须是对象或 null".into(),
                        ));
                    }
                    chapter[key.as_str()] = value.clone();
                }
                other => {
                    return Err(ToolError::InvalidArguments(format!(
                        "chapter.patch 不开放字段 {other}"
                    )));
                }
            }
        }
        let fields = changed_fields(&before, &chapter);
        chapters[position] = chapter.clone();
        project["chapters"] = Value::Array(chapters);
        project["updated_at_ms"] = json!(current_time_ms());
        let saved = !dry_run && !fields.is_empty();
        if saved {
            self.store
                .save_novel_project(&project_id, &project)
                .map_err(|err| ToolError::Failed(err.to_string()))?;
        }
        Ok(json!({
            "project_id": project_id,
            "chapter_index": chapter_index,
            "dry_run": dry_run,
            "saved": saved,
            "changed_fields": fields,
            "before": before,
            "after": chapter
        }))
    }
}
