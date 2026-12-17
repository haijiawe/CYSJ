//! 世界书补丁工具。

use super::helpers::*;
use super::*;

pub(super) struct WorldbookPatchTool {
    pub(super) store: Store,
    pub(super) default_world: String,
}

#[async_trait]
impl Tool for WorldbookPatchTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "worldbook.patch",
            "修改世界书条目：按 operations 逐条 upsert 或 delete，支持 dry_run 预览和逐字段合并；未提供的字段保持原值。写操作需要审批。",
            json!({
                "type": "object",
                "properties": {
                    "world": {"type": "string", "description": "世界名；省略时使用当前世界"},
                    "create_world": {"type": "boolean", "description": "世界不存在时是否创建，默认 false"},
                    "dry_run": {"type": "boolean", "description": "只预览 diff，不保存"},
                    "operations": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": 50,
                        "items": {
                            "type": "object",
                            "properties": {
                                "op": {"type": "string", "enum": ["upsert", "delete"]},
                                "id": {"type": "string", "description": "条目 id；upsert 省略时新建"},
                                "entry": {
                                    "type": "object",
                                    "description": "要合并进条目的字段，如 key/content/comment/disable"
                                }
                            },
                            "required": ["op"]
                        }
                    }
                },
                "required": ["operations"]
            }),
            ToolPermission::Write,
        )
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let world =
            optional_text(&arguments, "world").unwrap_or_else(|| self.default_world.clone());
        let dry_run = optional_bool(&arguments, "dry_run", false);
        let create_world = optional_bool(&arguments, "create_world", false);
        let exists = self.store.world_exists(&world);
        if !exists && !create_world {
            return Err(ToolError::Failed(format!(
                "世界书 {world} 不存在；确需新建请传 create_world=true"
            )));
        }
        let mut book = if exists {
            self.store
                .load_world(&world)
                .map_err(|err| ToolError::Failed(err.to_string()))?
        } else {
            WorldInfoBook::default()
        };
        let before_count = book.entries.len();
        let operations = arguments
            .get("operations")
            .and_then(Value::as_array)
            .filter(|items| !items.is_empty())
            .ok_or_else(|| ToolError::InvalidArguments("operations 必须是非空数组".into()))?;
        if operations.len() > 50 {
            return Err(ToolError::InvalidArguments(
                "一次最多 50 个 operation".into(),
            ));
        }

        let mut next_id = book
            .entries
            .keys()
            .filter_map(|key| key.parse::<u64>().ok())
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let mut next_uid = book
            .entries
            .values()
            .map(|entry| entry.uid)
            .max()
            .unwrap_or(1000)
            .saturating_add(1);
        let mut changes = Vec::new();

        for operation in operations {
            let op = required_text(operation, "op")?;
            match op.as_str() {
                "upsert" => {
                    let patch = operation
                        .get("entry")
                        .and_then(Value::as_object)
                        .ok_or_else(|| {
                            ToolError::InvalidArguments("upsert 需要 entry 对象".into())
                        })?;
                    let requested_id = optional_text(operation, "id");
                    let id = match requested_id {
                        Some(id) => id,
                        None => {
                            while book.entries.contains_key(&next_id.to_string()) {
                                next_id += 1;
                            }
                            let id = next_id.to_string();
                            next_id += 1;
                            id
                        }
                    };
                    let before = book
                        .entries
                        .get(&id)
                        .map(|entry| serde_json::to_value(entry).unwrap_or(Value::Null));
                    let mut merged = before.clone().unwrap_or_else(|| json!({}));
                    merge_json(&mut merged, &Value::Object(patch.clone()));
                    let mut parsed: WorldInfoEntry =
                        serde_json::from_value(merged).map_err(|err| {
                            ToolError::InvalidArguments(format!(
                                "条目 {id} 合并后字段不合法: {err}"
                            ))
                        })?;
                    if before.is_none() && parsed.uid == 0 {
                        parsed.uid = next_uid;
                        next_uid += 1;
                    }
                    if let Some((other_id, _)) = book
                        .entries
                        .iter()
                        .find(|(other_id, entry)| *other_id != &id && entry.uid == parsed.uid)
                    {
                        return Err(ToolError::InvalidArguments(format!(
                            "条目 {id} 的 uid {} 与 {other_id} 重复",
                            parsed.uid
                        )));
                    }
                    let after = serde_json::to_value(&parsed).unwrap_or(Value::Null);
                    let fields = changed_fields(&before.clone().unwrap_or(Value::Null), &after);
                    book.entries.insert(id.clone(), parsed);
                    changes.push(json!({
                        "op": "upsert",
                        "id": id,
                        "created": before.is_none(),
                        "changed_fields": fields,
                        "before": before,
                        "after": after
                    }));
                }
                "delete" => {
                    let id = required_text(operation, "id")?;
                    let before = book
                        .entries
                        .remove(&id)
                        .map(|entry| serde_json::to_value(entry).unwrap_or(Value::Null))
                        .ok_or_else(|| {
                            ToolError::InvalidArguments(format!("要删除的世界书条目 {id} 不存在"))
                        })?;
                    changes.push(json!({
                        "op": "delete",
                        "id": id,
                        "before": before,
                        "after": Value::Null
                    }));
                }
                other => {
                    return Err(ToolError::InvalidArguments(format!(
                        "不支持的 op: {other}，只支持 upsert/delete"
                    )));
                }
            }
        }

        let after_count = book.entries.len();
        let saved = !dry_run && !changes.is_empty();
        if saved {
            self.store
                .save_world(&world, &book)
                .map_err(|err| ToolError::Failed(err.to_string()))?;
        }
        Ok(json!({
            "world": world,
            "dry_run": dry_run,
            "saved": saved,
            "before_count": before_count,
            "after_count": after_count,
            "changes": changes
        }))
    }
}

// ---------------------------------------------------------------------------
// character.patch
// ---------------------------------------------------------------------------
