// 从 lib.rs 拆出：世界书条目与定时世界信息。
// 类型与函数原样搬移，use super::* 继承 crate 根的导入，对外路径不变。

use super::*;

/// 聊天页快捷回复。点击后填入输入框，不直接发送。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct WorldInfoEntry {
    pub uid: u64,
    pub key: Vec<String>,
    pub keysecondary: Vec<String>,
    pub comment: String,
    pub content: String,
    pub constant: bool,
    pub vectorized: bool,
    #[serde(default = "default_true")]
    pub selective: bool,
    #[serde(rename = "selectiveLogic")]
    pub selective_logic: i64,
    #[serde(rename = "addMemo")]
    pub add_memo: bool,
    pub order: i64,
    /// 0=角色定义前 1=角色定义后 2=作者注释前 3=作者注释后 4=指定深度
    pub position: Value,
    pub disable: bool,
    #[serde(rename = "excludeRecursion")]
    pub exclude_recursion: bool,
    #[serde(rename = "preventRecursion")]
    pub prevent_recursion: bool,
    /// 允许布尔或数字：`true` 等价于层级 1，数字表示首次参与递归的层级。
    #[serde(rename = "delayUntilRecursion")]
    pub delay_until_recursion: Value,
    /// 以下六个开关控制按哪些文本触发：条目可以只按 persona、角色描述、人格、
    /// 深度提示、场景或作者注触发，而不是只能扫聊天记录。
    #[serde(rename = "matchPersonaDescription")]
    pub match_persona_description: bool,
    #[serde(rename = "matchCharacterDescription")]
    pub match_character_description: bool,
    #[serde(rename = "matchCharacterPersonality")]
    pub match_character_personality: bool,
    #[serde(rename = "matchCharacterDepthPrompt")]
    pub match_character_depth_prompt: bool,
    #[serde(rename = "matchScenario")]
    pub match_scenario: bool,
    #[serde(rename = "matchCreatorNotes")]
    pub match_creator_notes: bool,
    #[serde(default = "default_probability")]
    pub probability: i64,
    #[serde(rename = "useProbability", default = "default_true")]
    pub use_probability: bool,
    pub depth: i64,
    pub group: String,
    #[serde(rename = "groupOverride")]
    pub group_override: bool,
    #[serde(rename = "groupWeight", default = "default_group_weight")]
    pub group_weight: i64,
    #[serde(rename = "scanDepth")]
    pub scan_depth: Option<Value>,
    /// 该条目不计入世界书预算，但仍会正常计数、注入。
    #[serde(rename = "ignoreBudget")]
    pub ignore_budget: bool,
    #[serde(rename = "caseSensitive")]
    pub case_sensitive: Option<Value>,
    #[serde(rename = "matchWholeWords")]
    pub match_whole_words: Option<Value>,
    #[serde(rename = "useGroupScoring")]
    pub use_group_scoring: Option<Value>,
    #[serde(rename = "automationId")]
    pub automation_id: String,
    pub role: i64,
    pub sticky: i64,
    pub cooldown: i64,
    pub delay: i64,
    /// `outletName`：position=7 时把内容送到命名 outlet。
    #[serde(rename = "outletName")]
    pub outlet_name: String,
    /// 条目的 `extensions` 容器；保存时原样写回，避免丢三方扩展字段。
    #[serde(default = "default_world_extensions")]
    pub extensions: Value,
    /// `characterFilter`：按角色名/标签包含或排除本条目。
    #[serde(rename = "characterFilter")]
    pub character_filter: Option<Value>,
    /// `triggers`：自动化扩展使用的触发描述，当前原样保留。
    #[serde(default)]
    pub triggers: Vec<Value>,
    /// 设定分类：`item` / `faction` / `nation` / `location` / `event` / `rule` /
    /// `race` / `profession` / `relation` / `other`；空串表示普通世界书条目（未归类）。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
    /// 给目录、检索和配置编辑器看的短摘要；不代替 content，也不参与触发。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub summary: String,
    /// 自由标签，用于后台筛选；与 `key`（触发词）分开，不影响提示词激活。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// 分类基础字段：用统一 key/value/note 收纳不同题材和分类的专属信息。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_fields: Vec<WorldCustomField>,
    /// 设定之间的关系网；`target` 存目标条目的 uid（字符串）或外部名称。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relations: Vec<WorldRelation>,
}

/// 世界设定条目的一条有向关系。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct WorldRelation {
    /// 目标条目的 uid（字符串）或外部名称。
    pub target: String,
    /// 关系名称，例如“属于”“敌对”“位于”“持有”。
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

/// 后台「设定」分类的稳定键与显示名；前端顺序与文案以此为准。
pub const WORLD_ENTRY_KINDS: [(&str, &str); 10] = [
    ("item", "物品"),
    ("faction", "势力"),
    ("nation", "国家"),
    ("location", "地点"),
    ("event", "历史事件"),
    ("rule", "规则体系"),
    ("race", "种族生物"),
    ("profession", "职业技能"),
    ("relation", "关系"),
    ("other", "其他"),
];

pub fn is_world_entry_kind(kind: &str) -> bool {
    WORLD_ENTRY_KINDS.iter().any(|(key, _)| *key == kind)
}

pub fn world_entry_kind_label(kind: &str) -> &'static str {
    WORLD_ENTRY_KINDS
        .iter()
        .find(|(key, _)| *key == kind)
        .map(|(_, label)| *label)
        .unwrap_or("未分类")
}

fn default_world_extensions() -> Value {
    serde_json::json!({})
}

impl WorldInfoEntry {
    pub fn position_number(&self) -> i64 {
        let direct = match &self.position {
            Value::Number(n) => n.as_i64(),
            Value::String(s) => s.parse().ok(),
            _ => None,
        };
        direct
            .or_else(|| self.extensions.get("position").and_then(Value::as_i64))
            .unwrap_or(0)
    }

    /// 世界书角色：0=system 1=user 2=assistant。只对 `atDepth` 有意义。
    pub fn role_name(&self) -> &'static str {
        match self.role {
            1 => "user",
            2 => "assistant",
            _ => "system",
        }
    }

    /// `characterFilter` 语义：names/tags 命中才包含；`isExclude=true` 时命中就排除。
    /// 没有过滤器或过滤器为空表示对所有角色生效。
    pub fn applies_to_character(&self, id: &str, name: &str, tags: &[String]) -> bool {
        let Some(filter) = self.character_filter.as_ref().and_then(Value::as_object) else {
            return true;
        };
        let names: Vec<&str> = filter
            .get("names")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let filter_tags: Vec<&str> = filter
            .get("tags")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        if names.is_empty() && filter_tags.is_empty() {
            return true;
        }
        let name_hit = names
            .iter()
            .any(|item| item.eq_ignore_ascii_case(id) || item.eq_ignore_ascii_case(name));
        let tag_hit = tags.iter().any(|tag| {
            filter_tags
                .iter()
                .any(|item| item.eq_ignore_ascii_case(tag))
        });
        let hit = name_hit || tag_hit;
        let exclude = filter
            .get("isExclude")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if exclude { !hit } else { hit }
    }

    pub fn is_enabled(&self) -> bool {
        !self.disable
    }

    /// `delayUntilRecursion` 兼容旧布尔值和数字层级；0 / false 表示关闭。
    pub fn delay_until_recursion_level(&self) -> usize {
        match &self.delay_until_recursion {
            Value::Bool(true) => 1,
            Value::Number(n) => n.as_u64().unwrap_or(0) as usize,
            Value::String(s) => s.parse().unwrap_or(0),
            _ => 0,
        }
    }
}

/// 世界通用资料：不绑定具体题材，所有世界共用；字段留空时不落盘。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct WorldProfile {
    /// 题材 / 类型（修仙、奇幻、科幻、现代、末世、自定义…），自由文本不设枚举。
    #[serde(skip_serializing_if = "String::is_empty")]
    pub genre: String,
    /// 世界简介 / 核心概念。
    #[serde(skip_serializing_if = "String::is_empty")]
    pub summary: String,
    /// 时代与舞台。
    #[serde(skip_serializing_if = "String::is_empty")]
    pub era: String,
    /// 基调与氛围。
    #[serde(skip_serializing_if = "String::is_empty")]
    pub tone: String,
    /// 标签，仅用于整理与筛选。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// 自定义字段：任意题材特有的属性（灵气等级、科技树、魔法代价…）。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub custom_fields: Vec<WorldCustomField>,
}

/// 通用自定义字段：世界、设定条目、角色资料、场景资料共用同一形状，
/// 让后台表单和 agent 工具不需要为每种题材重复造字段。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct WorldCustomField {
    pub key: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

/// 角色的通用基础资料：与平台角色卡正文分开存，方便编辑和题材扩展。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct CharacterProfile {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub gender: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub age: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub species: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub occupation: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub appearance: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub values: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub goals: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub fears: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub secrets: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub custom_fields: Vec<WorldCustomField>,
}

impl CharacterProfile {
    pub fn is_empty(&self) -> bool {
        self.gender.trim().is_empty()
            && self.age.trim().is_empty()
            && self.species.trim().is_empty()
            && self.occupation.trim().is_empty()
            && self.appearance.trim().is_empty()
            && self.values.trim().is_empty()
            && self.goals.trim().is_empty()
            && self.fears.trim().is_empty()
            && self.secrets.trim().is_empty()
            && self.custom_fields.is_empty()
    }
}

/// 场景/群像的通用基础资料；世界 ID、成员和发言策略仍留在 Group 顶层。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SceneProfile {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub place: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub time: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub mood: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub goal: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub summary: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub entry: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub exit: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub props: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub danger: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub custom_fields: Vec<WorldCustomField>,
}

impl SceneProfile {
    pub fn is_empty(&self) -> bool {
        self.place.trim().is_empty()
            && self.time.trim().is_empty()
            && self.mood.trim().is_empty()
            && self.goal.trim().is_empty()
            && self.summary.trim().is_empty()
            && self.entry.trim().is_empty()
            && self.exit.trim().is_empty()
            && self.props.trim().is_empty()
            && self.danger.trim().is_empty()
            && self.custom_fields.is_empty()
    }
}

/// 世界书文件：`{ 通用字段..., "custom_fields": [...], "entries": { "0": {...}, ... } }`。
/// 通用与自定义字段和 entries 同级平铺；旧文件只有 entries 时自动按空资料读取。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct WorldInfoBook {
    #[serde(flatten)]
    pub profile: WorldProfile,
    pub entries: BTreeMap<String, WorldInfoEntry>,
}

/// 聊天内的世界书计时状态。`start/end` 都是“聊天气泡条数”的快照；
/// `end > 当前条数` 表示仍然生效。只存 uid，旧聊天没有这个字段时视为空。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(default)]
pub struct TimedWorldEffect {
    pub start: usize,
    pub end: usize,
}

/// `chat_metadata.timedWorldInfo` 的 Rust 形态。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TimedWorldInfo {
    pub sticky: BTreeMap<u64, TimedWorldEffect>,
    pub cooldown: BTreeMap<u64, TimedWorldEffect>,
}

impl TimedWorldInfo {
    /// 清掉已经到期的效果，避免聊天越久 metadata 越大。
    pub fn prune(&mut self, chat_len: usize) {
        self.sticky.retain(|_, effect| effect.end > chat_len);
        self.cooldown.retain(|_, effect| effect.end > chat_len);
    }

    pub fn is_sticky(&self, uid: u64, chat_len: usize) -> bool {
        self.sticky
            .get(&uid)
            .is_some_and(|effect| effect.end > chat_len)
    }

    pub fn is_cooling(&self, uid: u64, chat_len: usize) -> bool {
        self.cooldown
            .get(&uid)
            .is_some_and(|effect| effect.end > chat_len)
    }

    /// 生成成功后推进计时。`start_len` 是回复落盘后的消息条数；
    /// 已经在计时中的条目不会因为再次触发被无限续期。
    pub fn record(&mut self, entries: &[WorldInfoEntry], activated: &[u64], start_len: usize) {
        for uid in activated {
            let Some(entry) = entries.iter().find(|entry| entry.uid == *uid) else {
                continue;
            };
            if entry.sticky > 0 && !self.sticky.contains_key(uid) {
                self.sticky.insert(
                    *uid,
                    TimedWorldEffect {
                        start: start_len,
                        end: start_len.saturating_add(entry.sticky as usize),
                    },
                );
            }
            if entry.cooldown > 0 && !self.cooldown.contains_key(uid) {
                self.cooldown.insert(
                    *uid,
                    TimedWorldEffect {
                        start: start_len,
                        end: start_len.saturating_add(entry.cooldown as usize),
                    },
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn world_entry_kind_and_relations_round_trip() {
        for (kind, _) in WORLD_ENTRY_KINDS {
            assert!(is_world_entry_kind(kind));
            assert!(!world_entry_kind_label(kind).is_empty());
        }
        assert!(!is_world_entry_kind(""));
        assert!(!is_world_entry_kind("unknown"));

        let entry = WorldInfoEntry {
            kind: "faction".into(),
            summary: "修仙界第一剑宗".into(),
            tags: vec!["主线".into(), "青岚".into()],
            custom_fields: vec![WorldCustomField {
                key: "领袖".into(),
                value: "玄霄".into(),
                note: "闭死关中".into(),
            }],
            relations: vec![WorldRelation {
                target: "41".into(),
                label: "敌对".into(),
                note: "争夺灵脉".into(),
            }],
            ..Default::default()
        };
        let text = serde_json::to_string(&entry).unwrap();
        let back: WorldInfoEntry = serde_json::from_str(&text).unwrap();
        assert_eq!(back.kind, "faction");
        assert_eq!(back.summary, "修仙界第一剑宗");
        assert_eq!(back.custom_fields.len(), 1);
        assert_eq!(back.custom_fields[0].key, "领袖");
        assert_eq!(back.tags, vec!["主线", "青岚"]);
        assert_eq!(back.relations.len(), 1);
        assert_eq!(back.relations[0].target, "41");
        assert_eq!(back.relations[0].label, "敌对");

        let empty_card = serde_json::to_string(&CharacterProfile::default()).unwrap();
        assert_eq!(empty_card, "{}");
        let profile: CharacterProfile = serde_json::from_str(
            r#"{"gender":"女","goals":"查清飞升","custom_fields":[{"key":"灵根","value":"火"}]}"#,
        )
        .unwrap();
        assert!(!profile.is_empty());
        assert_eq!(profile.goals, "查清飞升");
        assert_eq!(profile.custom_fields[0].value, "火");
        let scene: SceneProfile = serde_json::from_str(
            r#"{"place":"东廊","time":"夜巡","custom_fields":[{"key":"天气","value":"雨"}]}"#,
        )
        .unwrap();
        assert!(!scene.is_empty());
        assert_eq!(scene.place, "东廊");
        assert!(SceneProfile::default().is_empty());

        let card: crate::CharacterCard = serde_json::from_value(serde_json::json!({
            "name": "沈照微",
            "profile": { "occupation": "丹房执事", "fears": "炉火失控" }
        }))
        .unwrap();
        assert_eq!(card.profile.occupation, "丹房执事");
        let exported = card.to_card_json();
        let reimported = crate::CharacterCard::from_card_json(&exported);
        assert_eq!(reimported.profile.fears, "炉火失控");

        // 旧数据没有新字段时也能反序列化。
        let legacy: WorldInfoEntry = serde_json::from_str("{}").unwrap();
        assert!(legacy.kind.is_empty());
        assert!(legacy.tags.is_empty());
        assert!(legacy.relations.is_empty());
    }

    #[test]
    fn world_profile_and_custom_fields_round_trip() {
        let mut book = WorldInfoBook {
            profile: WorldProfile {
                genre: "修仙".into(),
                summary: "灵气复苏三百年后的宗门世界".into(),
                era: "灵气纪元".into(),
                tone: "克制、悬疑".into(),
                tags: vec!["东方玄幻".into(), "宗门".into()],
                custom_fields: vec![WorldCustomField {
                    key: "灵气等级".into(),
                    value: "炼气→筑基→金丹→元婴".into(),
                    note: "突破需要灵石".into(),
                }],
            },
            entries: BTreeMap::new(),
        };
        book.entries.insert("1".into(), WorldInfoEntry::default());
        let text = serde_json::to_string(&book).unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        // 资料字段与 entries 同级平铺，旧读取方仍可直接读 entries。
        assert_eq!(value["genre"], "修仙");
        assert_eq!(value["custom_fields"][0]["key"], "灵气等级");
        assert!(value["entries"].is_object());
        let back: WorldInfoBook = serde_json::from_str(&text).unwrap();
        assert_eq!(back.profile, book.profile);
        assert_eq!(back.entries.len(), 1);

        // 旧世界文件只有 entries 时资料为空，不报错。
        let legacy: WorldInfoBook = serde_json::from_str(r#"{"entries":{}}"#).unwrap();
        assert!(legacy.profile.genre.is_empty());
        assert!(legacy.profile.custom_fields.is_empty());
    }
}
