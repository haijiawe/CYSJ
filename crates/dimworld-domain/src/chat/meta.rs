//! 会话 header 中 `chat_metadata` 的强类型核心视图。
//!
//! 只接管 schema 版本、会话设置及兼容旧聊天的原生字段；导演、节拍、心智、
//! 场景状态等功能分区仍保留在各自 key 下，读写时由 `apply_to_metadata`
//! 定向更新，不会覆盖其他模块的数据。

use super::*;

/// `chat_metadata.world_info` 的两种历史形态：单本世界书名字符串，或多本数组。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum ChatWorldInfo {
    Single(String),
    Multiple(Vec<String>),
}

impl ChatWorldInfo {
    pub fn first_world_id(&self) -> Option<String> {
        match self {
            Self::Single(value) => Some(value.trim().to_string()).filter(|value| !value.is_empty()),
            Self::Multiple(values) => values
                .iter()
                .map(|value| value.trim())
                .find(|value| !value.is_empty())
                .map(ToOwned::to_owned),
        }
    }
}

/// `chat_metadata` 中由会话核心直接拥有和校验的字段。
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ChatMeta {
    pub schema_version: u32,
    pub settings: Option<ChatSettings>,
    pub author_note: Option<String>,
    pub author_note_depth: Option<usize>,
    pub author_note_interval: Option<usize>,
    pub author_note_position: Option<i64>,
    pub author_note_role: Option<i64>,
    pub scenario: Option<String>,
    pub system_prompt: Option<String>,
    pub world_info: Option<ChatWorldInfo>,
    pub persona: Option<String>,
    pub variables: Option<BTreeMap<String, Value>>,
    pub scene_state: Option<SceneState>,
    pub actor_beliefs: Vec<ActorBelief>,
    pub relationship_log: Vec<RelationshipChange>,
    pub timed_world_info: Option<TimedWorldInfo>,
    pub floor_log: Vec<FloorEvent>,
    pub auto_summary_count: usize,
}

impl ChatMeta {
    /// 从 `chat_metadata` 对象里提取强类型核心字段；坏数据按缺失处理，不阻塞读取。
    pub fn from_metadata(metadata: &Value) -> Self {
        let settings = metadata
            .get("dimworld_rust_settings")
            .and_then(|value| serde_json::from_value(value.clone()).ok());
        let schema_version = metadata
            .get(super::CHAT_SCHEMA_VERSION_KEY)
            .and_then(Value::as_u64)
            .map(|value| value.min(u32::MAX as u64) as u32)
            .unwrap_or(0);
        let world_info = metadata
            .get("world_info")
            .and_then(|value| serde_json::from_value::<ChatWorldInfo>(value.clone()).ok())
            .and_then(|info| {
                let normalized = match info {
                    ChatWorldInfo::Single(text) => {
                        let text = text.trim().to_string();
                        (!text.is_empty()).then_some(ChatWorldInfo::Single(text))
                    }
                    ChatWorldInfo::Multiple(items) => {
                        let items: Vec<String> = items
                            .into_iter()
                            .map(|item| item.trim().to_string())
                            .filter(|item| !item.is_empty())
                            .collect();
                        (!items.is_empty()).then_some(ChatWorldInfo::Multiple(items))
                    }
                };
                normalized
            });
        let variables = metadata
            .get("variables")
            .and_then(Value::as_object)
            .map(|object| {
                object
                    .iter()
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect()
            });
        let scene_state = metadata
            .get("dimworld_scene_state")
            .and_then(|value| serde_json::from_value::<SceneState>(value.clone()).ok())
            .filter(|state| !state.is_empty());
        let actor_beliefs = metadata
            .get("dimworld_actor_beliefs")
            .and_then(|value| serde_json::from_value(value.clone()).ok())
            .unwrap_or_default();
        let relationship_log = metadata
            .get("dimworld_relationship_log")
            .and_then(|value| serde_json::from_value(value.clone()).ok())
            .unwrap_or_default();
        let timed_world_info = metadata
            .get("timedWorldInfo")
            .and_then(|value| serde_json::from_value(value.clone()).ok());
        let floor_log = metadata
            .get("dimworld_floor_log")
            .and_then(|value| serde_json::from_value(value.clone()).ok())
            .unwrap_or_default();
        let auto_summary_count = metadata
            .get("dimworld_auto_summary_count")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize;
        Self {
            schema_version,
            settings,
            author_note: super::meta_string(metadata, "note_prompt"),
            author_note_depth: super::meta_usize(metadata, "note_depth"),
            author_note_interval: super::meta_usize(metadata, "note_interval"),
            author_note_position: super::meta_i64(metadata, "note_position"),
            author_note_role: super::meta_i64(metadata, "note_role"),
            scenario: super::meta_string(metadata, "scenario"),
            system_prompt: super::meta_string(metadata, "system_prompt"),
            world_info,
            persona: super::meta_string(metadata, "persona"),
            variables,
            scene_state,
            actor_beliefs,
            relationship_log,
            timed_world_info,
            floor_log,
            auto_summary_count,
        }
    }

    /// 把强类型核心字段定向写回 `chat_metadata`，其他功能 key 原样保留。
    pub fn apply_to_metadata(&self, metadata: &mut serde_json::Map<String, Value>) {
        if self.schema_version > 0 {
            metadata.insert(
                super::CHAT_SCHEMA_VERSION_KEY.into(),
                serde_json::json!(self.schema_version),
            );
        } else {
            metadata.remove(super::CHAT_SCHEMA_VERSION_KEY);
        }
        match &self.settings {
            Some(settings) => {
                metadata.insert(
                    "dimworld_rust_settings".into(),
                    serde_json::to_value(settings).unwrap_or_else(|_| serde_json::json!({})),
                );
            }
            None => {
                metadata.remove("dimworld_rust_settings");
            }
        }
        super::set_meta_string(metadata, "note_prompt", self.author_note.as_deref());
        super::set_meta_usize(metadata, "note_depth", self.author_note_depth);
        super::set_meta_usize(metadata, "note_interval", self.author_note_interval);
        super::set_meta_i64(metadata, "note_position", self.author_note_position);
        super::set_meta_i64(metadata, "note_role", self.author_note_role);
        super::set_meta_string(metadata, "scenario", self.scenario.as_deref());
        super::set_meta_string(metadata, "system_prompt", self.system_prompt.as_deref());
        match &self.world_info {
            Some(info) => {
                metadata.insert(
                    "world_info".into(),
                    serde_json::to_value(info).unwrap_or(Value::Null),
                );
            }
            None => {
                metadata.remove("world_info");
            }
        }
        super::set_meta_string(metadata, "persona", self.persona.as_deref());
        match &self.variables {
            Some(variables) => {
                metadata.insert(
                    "variables".into(),
                    serde_json::to_value(variables).unwrap_or_else(|_| serde_json::json!({})),
                );
            }
            None => {
                metadata.remove("variables");
            }
        }
        match &self.scene_state {
            Some(state) if !state.is_empty() => {
                metadata.insert(
                    "dimworld_scene_state".into(),
                    serde_json::to_value(state).unwrap_or_else(|_| serde_json::json!({})),
                );
            }
            _ => {
                metadata.remove("dimworld_scene_state");
            }
        }
        if self.actor_beliefs.is_empty() {
            metadata.remove("dimworld_actor_beliefs");
        } else {
            metadata.insert(
                "dimworld_actor_beliefs".into(),
                serde_json::to_value(&self.actor_beliefs).unwrap_or_else(|_| serde_json::json!([])),
            );
        }
        let kept: Vec<&RelationshipChange> = self
            .relationship_log
            .iter()
            .rev()
            .take(super::RELATIONSHIP_LOG_LIMIT)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        if kept.is_empty() {
            metadata.remove("dimworld_relationship_log");
        } else {
            metadata.insert(
                "dimworld_relationship_log".into(),
                serde_json::to_value(kept).unwrap_or_else(|_| serde_json::json!([])),
            );
        }
        match &self.timed_world_info {
            Some(info) => {
                metadata.insert(
                    "timedWorldInfo".into(),
                    serde_json::to_value(info).unwrap_or_else(|_| serde_json::json!({})),
                );
            }
            None => {
                metadata.remove("timedWorldInfo");
            }
        }
        if self.floor_log.is_empty() {
            metadata.remove("dimworld_floor_log");
        } else {
            metadata.insert(
                "dimworld_floor_log".into(),
                serde_json::to_value(&self.floor_log).unwrap_or_else(|_| serde_json::json!([])),
            );
        }
        if self.auto_summary_count > 0 {
            metadata.insert(
                "dimworld_auto_summary_count".into(),
                serde_json::json!(self.auto_summary_count),
            );
        } else {
            metadata.remove("dimworld_auto_summary_count");
        }
    }

    /// 合成最终会话设置：显式设置优先，旧聊天原生字段补空缺。
    pub fn to_settings(&self) -> ChatSettings {
        let mut settings = self.settings.clone().unwrap_or_default();
        if settings.author_note.is_none() {
            settings.author_note = self.author_note.clone();
        }
        if settings.author_note_depth.is_none() {
            settings.author_note_depth = self.author_note_depth;
        }
        if settings.author_note_interval.is_none() {
            settings.author_note_interval = self.author_note_interval;
        }
        if settings.author_note_position.is_none() {
            settings.author_note_position = self.author_note_position;
        }
        if settings.author_note_role.is_none() {
            settings.author_note_role = self.author_note_role;
        }
        if settings.scenario_override.is_none() {
            settings.scenario_override = self.scenario.clone();
        }
        if settings.system_prompt_override.is_none() {
            settings.system_prompt_override = self.system_prompt.clone();
        }
        if settings.world_id.is_none() {
            settings.world_id = self
                .world_info
                .as_ref()
                .and_then(ChatWorldInfo::first_world_id);
        }
        if settings.persona_id.is_none() {
            settings.persona_id = self.persona.clone();
        }
        if settings.variables.is_none() {
            settings.variables = self.variables.clone();
        }
        if let Some(order) = settings.prompt_order.as_mut()
            && order.as_slice() == super::LEGACY_DEFAULT_PROMPT_ORDER
        {
            *order = super::DEFAULT_PROMPT_ORDER.to_vec();
        }
        settings
    }

    /// 应用一份新设置：同步强类型 settings 与旧聊天原生键；清空的字段同步移除。
    pub fn apply_settings(&mut self, settings: &ChatSettings) {
        self.settings = Some(settings.clone());
        self.author_note = settings.author_note.clone();
        self.author_note_depth = settings.author_note_depth;
        self.author_note_interval = settings.author_note_interval;
        self.author_note_position = settings.author_note_position;
        self.author_note_role = settings.author_note_role;
        self.scenario = settings.scenario_override.clone();
        self.system_prompt = settings.system_prompt_override.clone();
        self.world_info = settings
            .world_id
            .as_ref()
            .map(|value| ChatWorldInfo::Single(value.clone()));
        self.persona = settings.persona_id.clone();
        self.variables = settings.variables.clone();
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_meta_roundtrip_keeps_feature_keys() {
        let mut chat = ChatFile {
            header: serde_json::json!({
                "chat_metadata": {
                    "dimworld_director": { "enabled": true },
                    "dimworld_extra": { "place": "码头" },
                    "world_info": ["北海", "王城"],
                    "note_prompt": "旧作者注"
                }
            }),
            ..Default::default()
        };
        let mut settings = chat.settings();
        settings.author_note = None;
        settings.world_id = Some("新世界".into());
        settings.variables = Some([("weather".into(), Value::String("雨".into()))].into());
        chat.set_settings(&settings);

        let meta = &chat.header["chat_metadata"];
        assert_eq!(meta["world_info"], "新世界");
        assert!(meta.get("note_prompt").is_none());
        assert_eq!(meta["dimworld_director"]["enabled"], true);
        assert_eq!(meta["dimworld_extra"]["place"], "码头");
        assert_eq!(chat.settings().variables.unwrap()["weather"], "雨");
    }

    #[test]
    fn legacy_world_info_array_and_bad_fields_fall_back_safely() {
        let chat = ChatFile {
            header: serde_json::json!({
                "chat_metadata": {
                    "world_info": [" ", " 北海 ", "王城"],
                    "note_depth": "6",
                    "note_position": "not-a-number",
                    "variables": { "hp": 3 }
                }
            }),
            ..Default::default()
        };
        let meta = chat.chat_meta();
        assert_eq!(
            meta.world_info.as_ref().and_then(ChatWorldInfo::first_world_id),
            Some("北海".into())
        );
        let settings = meta.to_settings();
        assert_eq!(settings.world_id.as_deref(), Some("北海"));
        assert_eq!(settings.author_note_depth, Some(6));
        assert_eq!(settings.author_note_position, None);
        assert_eq!(settings.variables.unwrap()["hp"], 3);
    }
}