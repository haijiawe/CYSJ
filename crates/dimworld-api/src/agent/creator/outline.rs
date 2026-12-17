//! 大纲补丁工具。

use super::helpers::*;
use super::*;

pub(super) struct OutlinePatchTool {
    pub(super) store: Store,
}

pub(super) fn outline_array(project: &Value) -> Vec<Value> {
    project
        .pointer("/draft/outline")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

#[async_trait]
impl Tool for OutlinePatchTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "outline.patch",
            "修改小说项目 draft.outline：replace 整体替换，append 追加，upsert 按 index 覆盖，delete 删除。支持 dry_run 和 expected_updated_at_ms。写操作需要审批。",
            json!({
                "type": "object",
                "properties": {
                    "project_id": {"type": "string"},
                    "dry_run": {"type": "boolean"},
                    "expected_updated_at_ms": {"type": "integer", "minimum": 0},
                    "operations": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": 50,
                        "items": {
                            "type": "object",
                            "properties": {
                                "op": {"type": "string", "enum": ["replace", "append", "upsert", "delete"]},
                                "outline": {"type": "array", "items": {"type": "object"}},
                                "index": {"type": "integer", "minimum": 0},
                                "act": {"type": "object"}
                            },
                            "required": ["op"]
                        }
                    }
                },
                "required": ["project_id", "operations"]
            }),
            ToolPermission::Write,
        )
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let project_id = required_text(&arguments, "project_id")?;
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
        let before = outline_array(&project);
        let mut outline = before.clone();
        let operations = arguments
            .get("operations")
            .and_then(Value::as_array)
            .filter(|items| !items.is_empty())
            .ok_or_else(|| ToolError::InvalidArguments("operations 必须是非空数组".into()))?;
        let mut changes = Vec::new();
        for operation in operations {
            let op = required_text(operation, "op")?;
            match op.as_str() {
                "replace" => {
                    let items = operation
                        .get("outline")
                        .and_then(Value::as_array)
                        .ok_or_else(|| {
                            ToolError::InvalidArguments("replace 需要 outline 数组".into())
                        })?;
                    if items.iter().any(|item| !item.is_object()) {
                        return Err(ToolError::InvalidArguments(
                            "outline 的元素必须是对象".into(),
                        ));
                    }
                    outline = items.clone();
                    changes.push(json!({"op": "replace", "count": outline.len()}));
                }
                "append" => {
                    let act = operation
                        .get("act")
                        .and_then(Value::as_object)
                        .ok_or_else(|| {
                            ToolError::InvalidArguments("append 需要 act 对象".into())
                        })?;
                    outline.push(Value::Object(act.clone()));
                    changes.push(json!({"op": "append", "index": outline.len() - 1}));
                }
                "upsert" => {
                    let index = operation
                        .get("index")
                        .and_then(Value::as_u64)
                        .ok_or_else(|| ToolError::InvalidArguments("upsert 需要 index".into()))?
                        as usize;
                    let act = operation
                        .get("act")
                        .and_then(Value::as_object)
                        .ok_or_else(|| {
                            ToolError::InvalidArguments("upsert 需要 act 对象".into())
                        })?;
                    if index < outline.len() {
                        outline[index] = Value::Object(act.clone());
                    } else if index == outline.len() {
                        outline.push(Value::Object(act.clone()));
                    } else {
                        return Err(ToolError::InvalidArguments(format!(
                            "upsert index {index} 超过当前大纲长度 {}",
                            outline.len()
                        )));
                    }
                    changes.push(json!({"op": "upsert", "index": index}));
                }
                "delete" => {
                    let index = operation
                        .get("index")
                        .and_then(Value::as_u64)
                        .ok_or_else(|| ToolError::InvalidArguments("delete 需要 index".into()))?
                        as usize;
                    if index >= outline.len() {
                        return Err(ToolError::InvalidArguments(format!(
                            "delete index {index} 超过当前大纲长度 {}",
                            outline.len()
                        )));
                    }
                    outline.remove(index);
                    changes.push(json!({"op": "delete", "index": index}));
                }
                other => {
                    return Err(ToolError::InvalidArguments(format!("不支持的 op: {other}")));
                }
            }
            if outline.len() > 200 {
                return Err(ToolError::InvalidArguments("大纲最多 200 条".into()));
            }
        }
        let changed = before != outline;
        let saved = !dry_run && changed;
        if saved {
            let previous_draft = project.get("draft").cloned().unwrap_or(Value::Null);
            let mut draft = previous_draft.clone();
            if !draft.is_object() {
                draft = json!({});
            }
            draft["outline"] = Value::Array(outline.clone());
            let now = current_time_ms();
            if previous_draft != draft {
                let mut versions = project
                    .get("versions")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                versions.push(json!({
                    "saved_at_ms": now,
                    "note": "Agent outline.patch",
                    "draft": previous_draft
                }));
                while versions.len() > 8 {
                    versions.remove(0);
                }
                project["versions"] = Value::Array(versions);
            }
            project["draft"] = draft;
            project["updated_at_ms"] = json!(now);
            self.store
                .save_novel_project(&project_id, &project)
                .map_err(|err| ToolError::Failed(err.to_string()))?;
        }
        Ok(json!({
            "project_id": project_id,
            "dry_run": dry_run,
            "saved": saved,
            "changed": changed,
            "changes": changes,
            "before": before,
            "after": outline
        }))
    }
}

// ---------------------------------------------------------------------------
// 注册入口
// ---------------------------------------------------------------------------
