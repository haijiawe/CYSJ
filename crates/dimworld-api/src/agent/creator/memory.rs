//! 记忆合并与整理工具。

use super::helpers::*;
use super::*;

pub(super) struct MemoryConsolidateTool {
    pub(super) store: Store,
}

#[async_trait]
impl Tool for MemoryConsolidateTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "memory.consolidate",
            "整理记忆：dedupe 合并同作用域重复文本，compact 按重要度和时间保留上限，forget 按 id 遗忘。支持 dry_run 预览。写操作需要审批。",
            json!({
                "type": "object",
                "properties": {
                    "mode": {"type": "string", "enum": ["dedupe", "compact", "forget"]},
                    "scope": {"type": "string", "enum": ["current", "global", "character", "chat"], "description": "默认 current"},
                    "keep": {"type": "integer", "minimum": 1, "maximum": 500, "description": "compact 每个作用域保留多少条，默认 50"},
                    "ids": {"type": "array", "items": {"type": "string"}, "description": "forget 模式要删除的记忆 id"},
                    "dry_run": {"type": "boolean", "description": "只预览，不删除"}
                },
                "required": ["mode"]
            }),
            ToolPermission::Write,
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        let mode = required_text(&arguments, "mode")?;
        let scope_name = optional_text(&arguments, "scope").unwrap_or_else(|| "current".into());
        let dry_run = optional_bool(&arguments, "dry_run", false);
        let keep = arguments
            .get("keep")
            .and_then(Value::as_u64)
            .unwrap_or(50)
            .clamp(1, 500) as usize;
        let scopes = selected_memory_scopes(&scope_name, context)?;
        let grouped = memory_scope_records(&self.store, &scopes)?;
        let before = grouped
            .iter()
            .map(|(_, records)| records.len())
            .sum::<usize>();
        let mut removed: Vec<Value> = Vec::new();
        let mut kept_ids: BTreeSet<String> = BTreeSet::new();

        if mode == "forget" {
            let ids = arguments
                .get("ids")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            if ids.is_empty() {
                return Err(ToolError::InvalidArguments(
                    "forget 模式需要非空 ids 数组".into(),
                ));
            }
            for (scope, records) in &grouped {
                for record in records {
                    if ids.iter().any(|id| id == &record.id) {
                        removed.push(json!({
                            "scope": scope.owner_key(),
                            "id": record.id,
                            "text": truncate_chars(&record.text, 80),
                            "reason": "explicit_forget"
                        }));
                    } else {
                        kept_ids.insert(record.id.clone());
                    }
                }
            }
        } else {
            for (scope, records) in &grouped {
                let mut by_text: BTreeMap<String, Vec<&MemoryRecord>> = BTreeMap::new();
                for record in records {
                    by_text
                        .entry(normalized_memory_text(&record.text))
                        .or_default()
                        .push(record);
                }
                let mut candidates: Vec<&MemoryRecord> = Vec::new();
                for mut same_text in by_text.into_values() {
                    same_text.sort_by(|left, right| {
                        right
                            .normalized_importance()
                            .cmp(&left.normalized_importance())
                            .then_with(|| right.updated_at_ms.cmp(&left.updated_at_ms))
                            .then_with(|| left.id.cmp(&right.id))
                    });
                    let keep_record = same_text[0];
                    candidates.push(keep_record);
                    for duplicate in same_text.iter().skip(1) {
                        removed.push(json!({
                            "scope": scope.owner_key(),
                            "id": duplicate.id,
                            "text": truncate_chars(&duplicate.text, 80),
                            "reason": "duplicate_text",
                            "kept_id": keep_record.id
                        }));
                    }
                }
                if mode == "compact" && candidates.len() > keep {
                    candidates.sort_by(|left, right| {
                        right
                            .normalized_importance()
                            .cmp(&left.normalized_importance())
                            .then_with(|| right.updated_at_ms.cmp(&left.updated_at_ms))
                    });
                    for dropped in candidates.iter().skip(keep) {
                        removed.push(json!({
                            "scope": scope.owner_key(),
                            "id": dropped.id,
                            "text": truncate_chars(&dropped.text, 80),
                            "reason": "compact_over_limit"
                        }));
                    }
                    candidates.truncate(keep);
                }
                for record in candidates {
                    kept_ids.insert(record.id.clone());
                }
            }
        }

        let mut deleted = 0usize;
        if !dry_run {
            for item in &removed {
                let scope = scopes
                    .iter()
                    .find(|scope| scope.owner_key() == item["scope"].as_str().unwrap_or_default());
                if let (Some(scope), Some(id)) = (scope, item["id"].as_str())
                    && self
                        .store
                        .delete_memory(scope, id)
                        .map_err(|err| ToolError::Failed(err.to_string()))?
                {
                    deleted += 1;
                }
            }
        }
        Ok(json!({
            "mode": mode,
            "scope": scope_name,
            "dry_run": dry_run,
            "keep": keep,
            "before": before,
            "after": if dry_run { before.saturating_sub(removed.len()) } else { before.saturating_sub(deleted) },
            "removed_count": removed.len(),
            "deleted_count": deleted,
            "kept_ids": kept_ids,
            "removed": removed
        }))
    }
}

// ---------------------------------------------------------------------------
// chapter.read / chapter.patch / outline.patch
// ---------------------------------------------------------------------------
