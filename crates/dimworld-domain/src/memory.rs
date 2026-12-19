// 从 lib.rs 拆出：角色认知与长期记忆条目。
// 类型与函数原样搬移，use super::* 继承 crate 根的导入，对外路径不变。

use super::*;

/// 角色对另一个角色的认知。`actor_id` 是持有认知的人，`target_id` 是被认知的人。
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct ActorBelief {
    pub actor_id: String,
    pub target_id: String,
    /// 自由文本，例如“戒备但愿意合作”。
    pub attitude: String,
    /// -100（敌意）到 100（完全信任）。
    pub trust: i32,
    /// 这个角色认为对方知道的事实。
    pub knows: Vec<String>,
    pub notes: String,
}

impl ActorBelief {
    pub fn is_empty(&self) -> bool {
        self.actor_id.trim().is_empty() && self.target_id.trim().is_empty()
    }

    pub fn render(&self) -> String {
        let mut parts = Vec::new();
        if !self.attitude.trim().is_empty() {
            parts.push(format!("态度：{}", self.attitude.trim()));
        }
        parts.push(format!("信任：{}/100", self.trust.clamp(-100, 100)));
        let knows = self
            .knows
            .iter()
            .map(|fact| fact.trim())
            .filter(|fact| !fact.is_empty())
            .collect::<Vec<_>>();
        if !knows.is_empty() {
            parts.push(format!("你认为对方知道：{}", knows.join("；")));
        }
        if !self.notes.trim().is_empty() {
            parts.push(format!("备注：{}", self.notes.trim()));
        }
        format!("对 {}：{}", self.target_id.trim(), parts.join("；"))
    }
}

/// 一次角色关系变化记录：谁对谁的态度/信任变了、从哪来。
/// 只追加最近若干条到聊天 header，跟着会话分支与导出一起走。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct RelationshipChange {
    pub at_ms: u64,
    /// `manual`（后台手改）/ `auto_scene`（场景推断）/ `memory_extract`（记忆抽取）。
    pub source: String,
    /// `formed`（新形成）/ `shift`（变化）/ `removed`（移除）。
    pub kind: String,
    pub actor_id: String,
    pub target_id: String,
    pub before_trust: i32,
    pub after_trust: i32,
    pub trust_delta: i32,
    pub before_attitude: String,
    pub after_attitude: String,
    pub summary: String,
}

/// 聊天文件：首行 header（chat_metadata 等），后续每行一条消息。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatFile {
    pub header: Value,
    pub messages: Vec<ChatMessage>,
    /// 只在编译时使用：调用方把历史截断做 regenerate 时，仍按原聊天长度
    /// 评估世界书计时。不会写入 JSONL，也不参与 API 序列化。
    #[serde(skip)]
    pub timing_len_hint: Option<usize>,
}

// ---------------------------------------------------------------------------
// 记忆：作用域、记录、命中结果
// ---------------------------------------------------------------------------

/// 记忆库的归属范围。一个角色/群可以有多层记忆，但每条记录只属于一个 scope。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MemoryScope {
    #[default]
    Global,
    Character {
        character_id: String,
    },
    Chat {
        character_id: String,
        chat_id: String,
    },
    Group {
        group_id: String,
    },
    GroupMember {
        group_id: String,
        character_id: String,
    },
    World {
        world_id: String,
    },
}

impl MemoryScope {
    /// 稳定、可读的 owner key，用于 API 过滤和 UI 展示。
    pub fn owner_key(&self) -> String {
        match self {
            Self::Global => "global".into(),
            Self::Character { character_id } => format!("character:{character_id}"),
            Self::Chat {
                character_id,
                chat_id,
            } => format!("chat:{character_id}/{chat_id}"),
            Self::Group { group_id } => format!("group:{group_id}"),
            Self::GroupMember {
                group_id,
                character_id,
            } => format!("group_member:{group_id}/{character_id}"),
            Self::World { world_id } => format!("world:{world_id}"),
        }
    }

    pub fn is_private(&self) -> bool {
        matches!(self, Self::GroupMember { .. })
    }

    pub fn character_id(&self) -> Option<&str> {
        match self {
            Self::Character { character_id }
            | Self::Chat { character_id, .. }
            | Self::GroupMember { character_id, .. } => Some(character_id),
            _ => None,
        }
    }

    pub fn group_id(&self) -> Option<&str> {
        match self {
            Self::Group { group_id } | Self::GroupMember { group_id, .. } => Some(group_id),
            _ => None,
        }
    }
}

/// 记忆的语义类型。类型不参与检索硬过滤，主要给 UI 分组和抽取提示词使用。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum MemoryKind {
    #[default]
    Fact,
    Event,
    Relationship,
    Promise,
    Preference,
    Secret,
    WorldState,
    Summary,
}

impl MemoryKind {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Fact => "事实",
            Self::Event => "事件",
            Self::Relationship => "关系",
            Self::Promise => "承诺",
            Self::Preference => "偏好",
            Self::Secret => "秘密",
            Self::WorldState => "世界",
            Self::Summary => "摘要",
        }
    }
}

/// 记忆的访问边界。
///
/// `shared` 在所属 scope 内可见；`private` / `character_only` 只对
/// `visible_to` 里的角色开放（列表为空时退回 scope 的所属角色）；
/// `faction` 对 `visible_to` 里的阵营或角色开放。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum MemoryVisibility {
    #[default]
    Shared,
    Private,
    Faction,
    CharacterOnly,
}

impl MemoryVisibility {
    pub fn label(self) -> &'static str {
        match self {
            Self::Shared => "shared",
            Self::Private => "private",
            Self::Faction => "faction",
            Self::CharacterOnly => "character_only",
        }
    }

    pub fn is_restricted(self) -> bool {
        !matches!(self, Self::Shared)
    }
}

/// 记忆来源，方便 UI 跳回原消息，也方便删除聊天时做清理。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct MemorySource {
    /// `chat` 或 `group`。
    pub chat_kind: String,
    pub character_id: Option<String>,
    pub group_id: Option<String>,
    pub chat_id: String,
    pub speaker_id: Option<String>,
    pub message_from: Option<usize>,
    pub message_to: Option<usize>,
}

/// 一条长期记忆。`scope` 决定它属于谁，`subject` 决定它“关于谁”。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct MemoryRecord {
    pub id: String,
    pub scope: MemoryScope,
    /// `user`、`character:<id>`、`group:<id>`、`world:<id>` 或自由标签。
    pub subject: Option<String>,
    pub kind: MemoryKind,
    pub text: String,
    /// 0..100；越高越优先保留。
    pub importance: u8,
    /// 0..1；模型抽取/人工确认的可信度。
    pub confidence: f32,
    pub visibility: MemoryVisibility,
    /// 允许读取这条记忆的角色 id 或阵营名。`shared` 忽略该字段；
    /// 受限可见性留空时退回 scope 的所属角色，避免旧 private 记录泄漏。
    pub visible_to: Vec<String>,
    pub tags: Vec<String>,
    pub source: MemorySource,
    /// 故事内时间，原样保留（`第 3 天傍晚`、`冬月初七`）。
    /// 与 `created_at_ms`（现实时钟）分开存：玩家一个晚上可以推进三个月的剧情，
    /// 拿现实时间去解析“昨天”会切到完全无关的窗口。
    pub in_world_time: Option<String>,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
    /// 新记录合并旧记录时，旧 id 记在这里，检索时跳过被覆盖记录。
    pub supersedes: Vec<String>,
    /// 现实时间有效期；`None` 表示不设边界。召回时按当前时间过滤。
    pub valid_from_ms: Option<u64>,
    pub valid_to_ms: Option<u64>,
    pub status: MemoryStatus,
    /// 创建、确认、归档等人工/自动变更记录，旧数据为空。
    pub audit: Vec<MemoryAuditEntry>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MemoryStatus {
    #[default]
    Active,
    Superseded,
    Archived,
}

impl MemoryStatus {
    pub fn is_active(self) -> bool {
        matches!(self, Self::Active)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct MemoryAuditEntry {
    /// `create` / `update` / `confirm` / `archive` / `supersede`。
    pub action: String,
    pub at_ms: u64,
    pub actor: Option<String>,
    pub note: Option<String>,
}

impl MemoryRecord {
    pub fn owner_key(&self) -> String {
        self.scope.owner_key()
    }

    pub fn normalized_importance(&self) -> u8 {
        self.importance.min(100)
    }

    pub fn normalized_confidence(&self) -> f32 {
        self.confidence.clamp(0.0, 1.0)
    }

    /// 受限记忆在 `visible_to` 为空时，退回 scope 自己的角色 owner。
    fn scope_owner_character(&self) -> Option<&str> {
        match &self.scope {
            MemoryScope::Character { character_id }
            | MemoryScope::Chat { character_id, .. }
            | MemoryScope::GroupMember { character_id, .. } => Some(character_id),
            MemoryScope::Global | MemoryScope::Group { .. } | MemoryScope::World { .. } => None,
        }
    }

    /// 当前说话者能否召回这条记忆。`faction` 是 Actor 的阵营字段。
    pub fn is_visible_to(&self, actor_id: &str, faction: Option<&str>) -> bool {
        match self.visibility {
            MemoryVisibility::Shared => true,
            MemoryVisibility::Private | MemoryVisibility::CharacterOnly => {
                if self.visible_to.iter().any(|id| id == actor_id) {
                    return true;
                }
                self.visible_to.is_empty()
                    && self
                        .scope_owner_character()
                        .is_some_and(|owner| owner == actor_id)
            }
            MemoryVisibility::Faction => {
                if self.visible_to.iter().any(|id| id == actor_id) {
                    return true;
                }
                if let Some(faction) = faction
                    && self.visible_to.iter().any(|id| id == faction)
                {
                    return true;
                }
                self.visible_to.is_empty()
                    && self
                        .scope_owner_character()
                        .is_some_and(|owner| owner == actor_id)
            }
        }
    }

    /// 当前时间是否可用于召回：状态必须是 active，且落在有效期内。
    /// 有效期按半开区间处理：`valid_from_ms <= now < valid_to_ms`。
    pub fn is_effective_at(&self, now_ms: u64) -> bool {
        self.status.is_active()
            && self.valid_from_ms.is_none_or(|from| now_ms >= from)
            && self.valid_to_ms.is_none_or(|to| now_ms < to)
    }

    pub fn audit(
        &mut self,
        action: impl Into<String>,
        actor: Option<String>,
        note: Option<String>,
    ) {
        let at_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_millis() as u64)
            .unwrap_or_default();
        self.audit.push(MemoryAuditEntry {
            action: action.into(),
            at_ms,
            actor,
            note,
        });
    }
}

/// 召回结果：记录 + 分数 + 为什么被选中。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MemoryHit {
    pub record: MemoryRecord,
    pub score: f32,
    pub reason: String,
}

/// 一次生成使用的记忆包。API 负责召回，core 只负责按作用域拼 prompt。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct MemoryBundle {
    pub global: Vec<MemoryHit>,
    pub character: Vec<MemoryHit>,
    pub chat: Vec<MemoryHit>,
    pub group: Vec<MemoryHit>,
    pub group_member: Vec<MemoryHit>,
    pub world: Vec<MemoryHit>,
}

impl MemoryBundle {
    pub fn is_empty(&self) -> bool {
        self.global.is_empty()
            && self.character.is_empty()
            && self.chat.is_empty()
            && self.group.is_empty()
            && self.group_member.is_empty()
            && self.world.is_empty()
    }

    pub fn all_hits(&self) -> Vec<&MemoryHit> {
        self.global
            .iter()
            .chain(self.character.iter())
            .chain(self.chat.iter())
            .chain(self.group.iter())
            .chain(self.group_member.iter())
            .chain(self.world.iter())
            .collect()
    }
}
