// 从 lib.rs 拆出：角色/成员的侧车资料与群聊策略。
// 类型与函数原样搬移，use super::* 继承 crate 根的导入，对外路径不变。

use super::*;

// ---------------------------------------------------------------------------
// 角色/NPC/bot 的侧车资料
// ---------------------------------------------------------------------------

/// 一个实体在角色扮演里的用途。角色卡格式不变，这个类型存在 sidecar 里。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ActorKind {
    Player,
    #[default]
    Character,
    Npc,
    Bot,
}

impl ActorKind {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Player => "玩家",
            Self::Character => "角色",
            Self::Npc => "NPC",
            Self::Bot => "Bot",
        }
    }
}

/// 单个 actor 的记忆开关。默认只允许角色记忆和群私有记忆；
/// 全局记忆与群共享记忆只属于导演/舞台层，演员不能开。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ActorMemoryPolicy {
    pub allow_global: bool,
    pub allow_character: bool,
    pub allow_group_shared: bool,
    pub allow_group_private: bool,
    /// 自动事实抽取默认关闭，避免静默产生模型费用。
    pub auto_extract: bool,
    /// 生成后自动推断场景/角色认知。和事实抽取分开，用户可以只开其中一个。
    #[serde(default)]
    pub auto_scene: bool,
}

impl Default for ActorMemoryPolicy {
    fn default() -> Self {
        Self {
            allow_global: false,
            allow_character: true,
            allow_group_shared: false,
            allow_group_private: true,
            auto_extract: false,
            auto_scene: false,
        }
    }
}

/// `data/actors/<id>.json` 的内容。`id` 与角色卡 id 一致。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ActorProfile {
    pub id: String,
    pub kind: ActorKind,
    pub display_name: String,
    pub world_id: Option<String>,
    pub faction: Option<String>,
    /// 该角色单独的模型 id；为空时使用全局演员模型。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// 该角色单独的思路强度（none/low/medium/high/max）；为空时不发送，
    /// 跟随会话预设或模型/网关默认。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>,
    /// 群聊自动选人时是否允许选中它；手动点名始终可以覆盖。
    pub auto_speak: bool,
    /// 这个角色自己的长期目标。导演会用它安排暗线推进；为空时由导演
    /// 从角色描述里推断一个短期意图，不写回角色卡。
    #[serde(default)]
    pub goal: String,
    pub memory_policy: ActorMemoryPolicy,
}

impl Default for ActorProfile {
    fn default() -> Self {
        Self {
            id: String::new(),
            kind: ActorKind::Character,
            display_name: String::new(),
            world_id: None,
            faction: None,
            model: None,
            reasoning_effort: None,
            auto_speak: true,
            goal: String::new(),
            memory_policy: ActorMemoryPolicy::default(),
        }
    }
}

/// 群成员的发言参数。权重和冷却只影响自动选人；显式指定发言者始终可以覆盖。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct GroupMemberConfig {
    /// 无明确语义命中时的相对权重，1 是最低值；0 也按 1 处理。
    pub weight: u32,
    /// 发言后至少隔多少条 assistant 消息才再次自动候选；0 表示不冷却。
    pub cooldown: u32,
    /// 既有约定 `talkativeness` 对齐：每轮主动接话的概率（0–100）。0 = 从不主动，
    /// 100 = 每轮都抢着说。只在 `natural` 策略下参与选人。
    pub talkativeness: u32,
}

impl Default for GroupMemberConfig {
    fn default() -> Self {
        Self {
            weight: 1,
            cooldown: 0,
            talkativeness: 50,
        }
    }
}

impl GroupMemberConfig {
    pub fn normalized_weight(&self) -> u32 {
        self.weight.clamp(1, 100)
    }

    /// 激活概率，按百分比返回；未配置时与默认值一致。
    pub fn activation_percent(&self) -> u32 {
        self.talkativeness.min(100)
    }
}

/// 群聊自动选人时用到的角色资料。只取语义判断需要的字段，不把整张角色卡
/// 拖进 domain 层，避免 domain 反向依赖 store。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GroupMemberProfile {
    pub id: String,
    pub name: String,
    pub description: String,
    pub personality: String,
    pub scenario: String,
    pub tags: Vec<String>,
}

impl GroupMemberProfile {
    pub(crate) fn searchable_text(&self) -> String {
        let mut text = format!(
            "{} {} {} {}",
            self.name, self.description, self.personality, self.scenario
        );
        if !self.tags.is_empty() {
            text.push(' ');
            text.push_str(&self.tags.join(" "));
        }
        text.to_lowercase()
    }
}

/// 群聊下一发言者的选择策略。旧群 JSON 没有这个字段，默认手动，不影响兼容。
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GroupSpeakerStrategy {
    #[default]
    Manual,
    RoundRobin,
    Mention,
    Random,
    /// 先看点名，再按角色资料与用户输入的语义重合度、成员权重和冷却选人。
    Smart,
    /// 既有约定 `NATURAL` 对齐：每人先按 `talkativeness` 掷一次"想不想说"，
    /// 想说的人里按权重挑一位；没人想说时从 talkativeness > 0 的人里挑。
    /// 每轮重新掷（与既有约定一致），所以同一条消息重新生成可能换人。
    Natural,
}

/// `group_generation_mode`：Swap=只换发言者角色卡，Append=合并所有成员卡，
/// AppendDisabled=合并所有成员卡且包含被静音成员。旧群没有这个字段时按 Swap。
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GroupGenerationMode {
    #[default]
    Swap,
    Append,
    AppendDisabled,
}

impl GroupGenerationMode {
    pub fn merges_cards(self) -> bool {
        !matches!(self, Self::Swap)
    }

    pub fn includes_disabled_cards(self) -> bool {
        matches!(self, Self::AppendDisabled)
    }
}
