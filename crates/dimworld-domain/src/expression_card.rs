//! 角色卡构建与字段回退规则。

use super::*;

impl CharacterCard {
    /// 兼容两种格式：v2 的 `{spec, data}`，以及旧版平铺字段。
    pub fn from_card_json(value: &Value) -> Self {
        let data = value.get("data").filter(|d| d.is_object()).unwrap_or(value);
        let mut card = Self {
            name: s(data, "name"),
            description: s(data, "description"),
            personality: s(data, "personality"),
            scenario: s(data, "scenario"),
            first_mes: s(data, "first_mes"),
            mes_example: s(data, "mes_example"),
            creator_notes: s(data, "creator_notes"),
            system_prompt: s(data, "system_prompt"),
            post_history_instructions: s(data, "post_history_instructions"),
            depth_prompt: parse_depth_prompt(data),
            alternate_greetings: arr(data, "alternate_greetings"),
            group_only_greetings: parse_group_only_greetings(data),
            regex_scripts: parse_regex_scripts(data),
            tags: arr(data, "tags"),
            creator: s(data, "creator"),
            character_version: s(data, "character_version"),
            character_book: data
                .get("character_book")
                .filter(|v| v.is_object())
                .cloned(),
            voice: data
                .get("extensions")
                .and_then(|extensions| extensions.get("dimworld_voice"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|voice| !voice.is_empty())
                .map(ToString::to_string),
            profile: parse_character_profile(data),
            raw: value.clone(),
            ..Default::default()
        };
        card.normalize();
        card
    }

    fn normalize(&mut self) {
        if self.name.trim().is_empty() {
            self.name = "Unnamed".to_string();
        }
    }

    /// 导出为角色卡 v2（通用格式）。
    pub fn to_card_json(&self) -> Value {
        let mut extensions = self
            .raw
            .get("data")
            .and_then(|data| data.get("extensions"))
            .filter(|extensions| extensions.is_object())
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));
        if let Some(depth) = &self.depth_prompt {
            extensions["depth_prompt"] = serde_json::json!({
                "prompt": depth.prompt,
                "depth": depth.depth,
                "role": depth.role,
            });
        }
        if let Some(voice) = &self.voice {
            extensions["dimworld_voice"] = Value::String(voice.clone());
        }
        if !self.profile.is_empty() {
            extensions["dimworld_profile"] =
                serde_json::to_value(&self.profile).unwrap_or(Value::Null);
        }
        if !self.regex_scripts.is_empty() {
            extensions["regex_scripts"] = Value::Array(
                self.regex_scripts
                    .iter()
                    .map(|script| {
                        serde_json::json!({
                            "id": script.id,
                            "scriptName": script.name,
                            "findRegex": script.find,
                            "replaceString": script.replace,
                            "trimStrings": [],
                            "placement": script.placement,
                            "disabled": !script.enabled,
                            "markdownOnly": false,
                            "promptOnly": script.prompt_only,
                            "runOnEdit": script.run_on_edit,
                            "minDepth": script.min_depth,
                            "maxDepth": script.max_depth,
                            "substituteRegex": 0
                        })
                    })
                    .collect(),
            );
        }

        let mut data = serde_json::json!({
            "name": self.name,
            "description": self.description,
            "personality": self.personality,
            "scenario": self.scenario,
            "first_mes": self.first_mes,
            "mes_example": self.mes_example,
            "creator_notes": self.creator_notes,
            "system_prompt": self.system_prompt,
            "post_history_instructions": self.post_history_instructions,
            "alternate_greetings": self.alternate_greetings,
            "group_only_greetings": self.group_only_greetings,
            "tags": self.tags,
            "creator": self.creator,
            "character_version": self.character_version,
            "extensions": extensions
        });
        if let Some(book) = &self.character_book {
            data["character_book"] = book.clone();
        }
        serde_json::json!({
            "spec": "chara_card_v2",
            "spec_version": "2.0",
            "data": data
        })
    }

    /// 把角色卡内嵌的 `data.character_book` 转成统一的世界书条目。
    ///
    /// 角色卡 v2 的字段名与独立世界书不同（`keys` / `insertion_order` /
    /// `enabled` / `position` 字符串），这里做一次归一化，后续扫描和注入
    /// 就与 `worlds/*.json` 走同一条路径。
    pub fn character_book_entries(&self) -> Vec<WorldInfoEntry> {
        let Some(book) = self.character_book.as_ref() else {
            return Vec::new();
        };
        let Some(entries) = book.get("entries").and_then(Value::as_array) else {
            return Vec::new();
        };

        entries
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| {
                let mut key = arr(entry, "keys");
                if key.is_empty() {
                    key = arr(entry, "key");
                }
                let content = s(entry, "content");
                if key.is_empty() || content.trim().is_empty() {
                    return None;
                }
                let position = match entry.get("position") {
                    Some(Value::String(p)) if p == "after_char" => serde_json::json!(1),
                    Some(Value::String(_)) => serde_json::json!(0),
                    Some(Value::Number(n)) => Value::Number(n.clone()),
                    _ => serde_json::json!(0),
                };
                Some(WorldInfoEntry {
                    uid: entry
                        .get("id")
                        .and_then(Value::as_u64)
                        .unwrap_or(index as u64),
                    key,
                    keysecondary: arr(entry, "secondary_keys"),
                    comment: s(entry, "comment"),
                    content,
                    constant: entry
                        .get("constant")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    selective: entry
                        .get("selective")
                        .and_then(Value::as_bool)
                        .unwrap_or(true),
                    order: entry
                        .get("insertion_order")
                        .and_then(Value::as_i64)
                        .unwrap_or(100),
                    position,
                    disable: !entry
                        .get("enabled")
                        .and_then(Value::as_bool)
                        .unwrap_or(true),
                    ignore_budget: entry
                        .get("ignoreBudget")
                        .and_then(Value::as_bool)
                        .or_else(|| {
                            entry
                                .get("extensions")
                                .and_then(|v| v.get("ignore_budget"))
                                .and_then(Value::as_bool)
                        })
                        .unwrap_or(false),
                    ..Default::default()
                })
            })
            .collect()
    }

    /// 系统提示：角色卡自带优先，否则用预设。
    pub fn effective_system_prompt(&self, preset_prompt: &str) -> String {
        if self.system_prompt.trim().is_empty() {
            preset_prompt.to_string()
        } else {
            self.system_prompt.clone()
        }
    }

    /// Post-History Instructions：角色卡非空时优先，否则用预设。
    pub fn effective_post_history_instructions(&self, preset_prompt: &str) -> String {
        if self.post_history_instructions.trim().is_empty() {
            preset_prompt.to_string()
        } else {
            self.post_history_instructions.clone()
        }
    }
}
