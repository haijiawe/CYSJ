//! 角色卡补丁工具。

use super::helpers::*;
use super::*;

const CHARACTER_TEXT_FIELDS: &[&str] = &[
    "name",
    "description",
    "personality",
    "scenario",
    "first_mes",
    "mes_example",
    "creator_notes",
    "system_prompt",
    "post_history_instructions",
];

const CHARACTER_LIST_FIELDS: &[&str] = &["tags", "alternate_greetings", "group_only_greetings"];

pub(super) struct CharacterPatchTool {
    pub(super) store: Store,
}

#[async_trait]
impl Tool for CharacterPatchTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "character.patch",
            "修改角色卡的白名单文本字段（人设、说话风格、场景、开场白、示例对话、标签等）；不开放 id、头像、raw 和底层二进制。支持 dry_run 预览。写操作需要审批。",
            json!({
                "type": "object",
                "properties": {
                    "id": {"type": "string", "description": "角色 id；省略时使用当前角色"},
                    "dry_run": {"type": "boolean", "description": "只预览变更，不保存"},
                    "patch": {
                        "type": "object",
                        "description": "只提交要改的字段",
                        "properties": {
                            "name": {"type": "string"},
                            "description": {"type": "string"},
                            "personality": {"type": "string"},
                            "scenario": {"type": "string"},
                            "first_mes": {"type": "string"},
                            "mes_example": {"type": "string"},
                            "creator_notes": {"type": "string"},
                            "system_prompt": {"type": "string"},
                            "post_history_instructions": {"type": "string"},
                            "tags": {"type": "array", "items": {"type": "string"}},
                            "alternate_greetings": {"type": "array", "items": {"type": "string"}},
                            "group_only_greetings": {"type": "array", "items": {"type": "string"}},
                            "voice": {"type": ["string", "null"]}
                        },
                        "additionalProperties": false
                    }
                },
                "required": ["patch"]
            }),
            ToolPermission::Write,
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        let id = optional_text(&arguments, "id")
            .or_else(|| context.actor_id.clone())
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| {
                ToolError::InvalidArguments("缺少角色 id，且当前运行没有角色上下文".into())
            })?;
        let dry_run = optional_bool(&arguments, "dry_run", false);
        let patch = required_object(&arguments, "patch")?;
        if patch.is_empty() {
            return Err(ToolError::InvalidArguments("patch 不能为空".into()));
        }
        let mut card = self
            .store
            .load_character(&id)
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        let before = serde_json::to_value(&card).unwrap_or(Value::Null);
        let mut changed = Vec::new();

        for (key, value) in patch {
            if CHARACTER_TEXT_FIELDS.contains(&key.as_str()) {
                let text = value
                    .as_str()
                    .ok_or_else(|| ToolError::InvalidArguments(format!("{key} 必须是字符串")))?;
                if key == "name" && text.trim().is_empty() {
                    return Err(ToolError::InvalidArguments("name 不能为空".into()));
                }
                let slot = match key.as_str() {
                    "name" => &mut card.name,
                    "description" => &mut card.description,
                    "personality" => &mut card.personality,
                    "scenario" => &mut card.scenario,
                    "first_mes" => &mut card.first_mes,
                    "mes_example" => &mut card.mes_example,
                    "creator_notes" => &mut card.creator_notes,
                    "system_prompt" => &mut card.system_prompt,
                    "post_history_instructions" => &mut card.post_history_instructions,
                    _ => unreachable!(),
                };
                if *slot != text {
                    *slot = text.to_string();
                    changed.push(key.clone());
                }
            } else if CHARACTER_LIST_FIELDS.contains(&key.as_str()) {
                let items = string_list(value, key)?;
                let slot = match key.as_str() {
                    "tags" => &mut card.tags,
                    "alternate_greetings" => &mut card.alternate_greetings,
                    "group_only_greetings" => &mut card.group_only_greetings,
                    _ => unreachable!(),
                };
                if *slot != items {
                    *slot = items;
                    changed.push(key.clone());
                }
            } else if key == "voice" {
                let voice = match value {
                    Value::Null => None,
                    Value::String(text) if text.trim().is_empty() => None,
                    Value::String(text) => Some(text.clone()),
                    _ => {
                        return Err(ToolError::InvalidArguments(
                            "voice 必须是字符串或 null".into(),
                        ));
                    }
                };
                if card.voice != voice {
                    card.voice = voice;
                    changed.push(key.clone());
                }
            } else {
                return Err(ToolError::InvalidArguments(format!(
                    "字段 {key} 不在角色卡白名单内"
                )));
            }
        }

        let after = serde_json::to_value(&card).unwrap_or(Value::Null);
        let saved = !dry_run && !changed.is_empty();
        if saved {
            self.store
                .save_character_json(&card)
                .map_err(|err| ToolError::Failed(err.to_string()))?;
        }
        let before_fields = changed
            .iter()
            .map(|field| {
                (
                    field.clone(),
                    before.get(field).cloned().unwrap_or(Value::Null),
                )
            })
            .collect::<Map<_, _>>();
        let after_fields = changed
            .iter()
            .map(|field| {
                (
                    field.clone(),
                    after.get(field).cloned().unwrap_or(Value::Null),
                )
            })
            .collect::<Map<_, _>>();
        Ok(json!({
            "id": id,
            "dry_run": dry_run,
            "saved": saved,
            "changed_fields": changed,
            "before": before_fields,
            "after": after_fields
        }))
    }
}

// ---------------------------------------------------------------------------
// story.check
// ---------------------------------------------------------------------------
