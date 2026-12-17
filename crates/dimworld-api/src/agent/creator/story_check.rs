//! 剧情一致性检查工具。

use super::helpers::*;
use super::*;

pub(super) struct StoryCheckTool {
    pub(super) store: Store,
    pub(super) default_world: String,
}

#[async_trait]
impl Tool for StoryCheckTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "story.check",
            "只读检查世界书、角色卡和当前场景的结构性一致性问题：空正文、空触发词、重复 key、场景在场角色不存在、角色必填字段为空。返回严重级别和证据，不做模型语义判断。",
            json!({
                "type": "object",
                "properties": {
                    "world": {"type": "string", "description": "世界名；省略时使用当前世界"},
                    "character_id": {"type": "string", "description": "额外检查的角色；场景检查使用当前会话"},
                    "chat_id": {"type": "string", "description": "额外检查的会话；显式提供时覆盖当前会话"},
                    "max_issues": {"type": "integer", "minimum": 1, "maximum": 100}
                }
            }),
            ToolPermission::Read,
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        let world =
            optional_text(&arguments, "world").unwrap_or_else(|| self.default_world.clone());
        let max_issues = arguments
            .get("max_issues")
            .and_then(Value::as_u64)
            .unwrap_or(60)
            .clamp(1, 100) as usize;
        let mut issues: Vec<Value> = Vec::new();
        let mut checked = json!({});

        if self.store.world_exists(&world) {
            let book = self
                .store
                .load_world(&world)
                .map_err(|err| ToolError::Failed(err.to_string()))?;
            checked["world"] = json!(world.clone());
            checked["world_entries"] = json!(book.entries.len());
            let mut key_owners: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for (id, entry) in &book.entries {
                if !entry.disable && entry.content.trim().is_empty() {
                    issues.push(json!({
                        "code": "worldbook.empty_content",
                        "severity": "warning",
                        "message": "启用的世界书条目正文为空",
                        "evidence": {"world": world, "entry": id, "key": entry.key}
                    }));
                }
                if !entry.constant
                    && entry
                        .key
                        .iter()
                        .chain(entry.keysecondary.iter())
                        .all(|key| key.trim().is_empty())
                {
                    issues.push(json!({
                        "code": "worldbook.empty_keys",
                        "severity": "warning",
                        "message": "非常驻条目没有任何触发词",
                        "evidence": {"world": world, "entry": id, "constant": entry.constant}
                    }));
                }
                for key in &entry.key {
                    let normalized = key.trim().to_lowercase();
                    if !normalized.is_empty() {
                        key_owners.entry(normalized).or_default().push(id.clone());
                    }
                }
            }
            for (key, ids) in key_owners {
                if ids.len() > 1 {
                    issues.push(json!({
                        "code": "worldbook.duplicate_key",
                        "severity": "warning",
                        "message": "同一触发词被多个世界书条目使用",
                        "evidence": {"world": world, "key": key, "entries": ids}
                    }));
                }
            }
        } else {
            issues.push(json!({
                "code": "worldbook.missing",
                "severity": "error",
                "message": "当前世界书不存在",
                "evidence": {"world": world}
            }));
        }

        let character_id = optional_text(&arguments, "character_id")
            .or_else(|| context.actor_id.clone())
            .filter(|value| !value.trim().is_empty());
        if let Some(id) = character_id.as_deref() {
            checked["character"] = json!(id);
            match self.store.load_character(id) {
                Ok(card) => {
                    if card.name.trim().is_empty() {
                        issues.push(json!({
                            "code": "character.empty_name",
                            "severity": "error",
                            "message": "角色卡缺少名字",
                            "evidence": {"character": id}
                        }));
                    }
                    if card.description.trim().is_empty() && card.personality.trim().is_empty() {
                        issues.push(json!({
                            "code": "character.empty_persona",
                            "severity": "warning",
                            "message": "角色卡描述和人格都为空",
                            "evidence": {"character": id}
                        }));
                    }
                }
                Err(err) => issues.push(json!({
                    "code": "character.missing",
                    "severity": "error",
                    "message": "角色卡不存在或无法读取",
                    "evidence": {"character": id, "error": err.to_string()}
                })),
            }
        }

        let chat_character = context.actor_id.clone();
        let chat_id = optional_text(&arguments, "chat_id")
            .or_else(|| context.chat_id.clone())
            .filter(|value| !value.trim().is_empty());
        if let (Some(character), Some(chat_id)) = (chat_character.as_deref(), chat_id.as_deref()) {
            if self.store.chat_exists(character, chat_id) {
                let chat = self
                    .store
                    .load_chat(character, chat_id)
                    .map_err(|err| ToolError::Failed(err.to_string()))?;
                let scene = chat.scene_state().unwrap_or_default();
                checked["scene"] = json!({
                    "character": character,
                    "chat": chat_id,
                    "present": scene.present
                });
                for present in &scene.present {
                    if present.trim().is_empty() {
                        continue;
                    }
                    if self.store.load_character(present).is_err() {
                        issues.push(json!({
                            "code": "scene.missing_character",
                            "severity": "error",
                            "message": "场景在场角色在角色库中不存在",
                            "evidence": {"chat": chat_id, "character": present}
                        }));
                    }
                }
                if scene.location.trim().is_empty() && !scene.recent_events.is_empty() {
                    issues.push(json!({
                        "code": "scene.missing_location",
                        "severity": "info",
                        "message": "场景已有近期事件但没有地点",
                        "evidence": {"chat": chat_id}
                    }));
                }
            } else {
                checked["scene"] = json!({"chat": chat_id, "exists": false});
            }
        }

        issues.truncate(max_issues);
        let errors = issues
            .iter()
            .filter(|issue| issue.get("severity").and_then(Value::as_str) == Some("error"))
            .count();
        let warnings = issues
            .iter()
            .filter(|issue| issue.get("severity").and_then(Value::as_str) == Some("warning"))
            .count();
        Ok(json!({
            "ok": errors == 0,
            "checked": checked,
            "counts": {"error": errors, "warning": warnings, "total": issues.len()},
            "issues": issues
        }))
    }
}

// ---------------------------------------------------------------------------
// rag.search
// ---------------------------------------------------------------------------
