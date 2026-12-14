// 从 ensemble.rs 拆出的参数与中间结构：只放宽可见性，字段原样保留。

use super::*;

#[derive(Debug, Deserialize)]
pub(crate) struct GroupSceneRequest {
    pub user_input: String,
    /// 调试/强制指定用；留空表示让所有在场演员自己判断。
    #[serde(default)]
    pub speaker_ids: Vec<String>,
    /// 只对某个成员说悄悄话；填了以后只广播给他。
    #[serde(default)]
    pub private_to: Option<String>,
    /// 本轮最多落盘几条；默认 4。
    #[serde(default)]
    pub max_messages: Option<usize>,
    /// 前端传入的输出风格/语言注；与舞台注合并后进入作者注。
    #[serde(default)]
    pub author_note: Option<String>,
    /// 多人接话：允许多个在场角色各说一句，而不是主接话人开口后其他人默认 pass。
    #[serde(default)]
    pub force_multi: bool,
    /// 开场/转场第一拍：先让独立旁白写一段画面，再让演员接话。
    /// 由前端按“当前场景还没有旁白、且还没演到第二拍”判断。
    #[serde(default)]
    pub narrate_before: bool,
    /// 本场镜头层。省略时沿用聊天 header 里保存的值，默认第一人称。
    #[serde(default)]
    pub perspective: Option<ScenePerspective>,
}

pub(crate) struct SceneCast {
    pub(crate) cast: Vec<String>,
    pub(crate) present: Vec<String>,
}

#[derive(Clone)]
pub(crate) struct SceneActorPlan {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) card: CharacterCard,
    pub(crate) request: ChatRequest,
    pub(crate) timed_world_info: TimedWorldInfo,
    pub(crate) variables: std::collections::BTreeMap<String, Value>,
    pub(crate) user_name: String,
    pub(crate) prompt_tokens: usize,
    pub(crate) order: usize,
    pub(crate) priority: i32,
    /// 玩家点名了别人：这个角色只能给即时反应，不能回答玩家的问题。
    pub(crate) reaction_only: bool,
    /// 这一轮至少给一个反应；只落在非被点名的第一个人身上。
    pub(crate) reaction_required: bool,
    /// 主接话人专用：把已经流出的正文前缀广播给同拍后续演员。
    pub(crate) progress: Option<tokio::sync::watch::Sender<String>>,
    /// 这个演员这一拍的调度卡；落盘后要记进群聊的 per-actor 账本。
    pub(crate) beat_contract: Option<super::beat::BeatContract>,
}

/// 这一拍玩家在跟谁说话。`names` 为空且 `group` 为真，表示对着全场说。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SceneAddressees {
    pub(crate) names: Vec<String>,
    pub(crate) group: bool,
    pub(crate) expects_reply: bool,
}

/// 玩家这一拍明确要求“低声只让某人听见”时，抽出来的舞台指令。
/// 模型偶尔只把“压低声音”写进正文、不填 `aside`，后端用这条指令兜底。
#[derive(Debug, Clone)]
pub(crate) struct StageAside {
    pub(crate) speaker: Option<String>,
    pub(crate) target: String,
}

pub(crate) struct ActorDraft {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) text: String,
    pub(crate) reasoning: String,
    pub(crate) delay_ms: u64,
    /// 演员自己声明的回话对象；只接受在场角色名或玩家名。
    pub(crate) reply_to: Option<String>,
    /// 只给 reply_to 听的低声道白；其他在场角色不会进入上下文。
    pub(crate) aside_to: Option<String>,
    pub(crate) turn_type: TurnType,
    pub(crate) timed_world_info: TimedWorldInfo,
    /// 群聊这一拍给这个演员排的牌；落盘时记进 per-actor 账本。
    pub(crate) beat_contract: Option<super::beat::BeatContract>,
    /// 演员本拍声明自己移动到的地点；空表示留在原地。
    pub(crate) move_to: Option<String>,
}

#[derive(Debug, Default)]
pub(crate) struct ActorDecision {
    pub(crate) speak: bool,
    pub(crate) text: String,
    pub(crate) delay_ms: u64,
    pub(crate) reply_to: Option<String>,
    pub(crate) aside: bool,
    pub(crate) turn_type: Option<String>,
    pub(crate) move_to: Option<String>,
}

/// 同一轮里已经落盘的一句，用来给后面的演员接话。
pub(crate) struct SaidLine {
    pub(crate) speaker_id: String,
    pub(crate) name: String,
    pub(crate) text: String,
    pub(crate) reply_to: Option<String>,
    pub(crate) aside_to: Option<String>,
    pub(crate) turn_type: TurnType,
    pub(crate) thread_id: Option<String>,
    /// 只有这些角色听见了；`None` 表示全场公开。
    pub(crate) earshot: Option<Vec<String>>,
}

pub(crate) enum ActorOutcome {
    Draft(Box<ActorDraft>),
    Passed,
    Failed(String),
}

#[derive(Debug, Clone)]
pub(crate) struct PrivateThread {
    pub(crate) id: String,
    pub(crate) next_id: String,
    pub(crate) other_id: String,
    pub(crate) other_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OffscreenTarget {
    pub(crate) location: String,
    pub(crate) actor_id: String,
    pub(crate) actor_name: String,
}

/// 并发阶段只生成、不落盘。落盘阶段按固定顺序串行写同一个 chat 文件，
/// 避免多个地点同时 `save_group_chat` 互相覆盖。
pub(crate) struct PreparedOffscreen {
    pub(crate) actor_id: String,
    pub(crate) actor_name: String,
    pub(crate) text: String,
    pub(crate) reasoning: String,
    pub(crate) timed_world_info: TimedWorldInfo,
    pub(crate) reply_to: Option<String>,
    pub(crate) turn_type: TurnType,
    pub(crate) present_ids: Vec<String>,
}

/// 分线心智复盘只带“这个角色自己的最后一句话”，模型调用可以并发；
/// 结果最后由主流程合并进同一份 chat，避免多个 header 写回互相覆盖。
#[derive(Debug, Clone)]
pub(crate) struct MindJob {
    pub(crate) actor_id: String,
    pub(crate) actor_name: String,
    pub(crate) text: String,
    pub(crate) model: String,
    pub(crate) goal: Option<String>,
}
