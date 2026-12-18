//! 单聊生成：types

use super::*;

/// 上游连接迟迟不返回首个事件时的上限。
pub(crate) const UPSTREAM_CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
/// 两个 SSE 事件之间的最大空闲；超时不能让连接无限挂着。
pub(crate) const UPSTREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(120);
/// 单轮生成的总上限，含最后一次落盘前的模型输出。
pub(crate) const UPSTREAM_TOTAL_TIMEOUT: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, Clone)]
pub(crate) enum FinishMode {
    Append,
    Continue,
    Swipe {
        index: usize,
        previous: String,
    },
    /// 沿用既有约定 impersonate：结果不写进聊天，只随 done 交给前端填进输入框。
    Discard,
}

/// 开流前就确定的东西：编译好的上下文、怎么收尾、要不要先把用户消息落盘。
pub(crate) struct PreparedTurn {
    pub(super) build: dimworld_core::PromptBuild,
    pub(super) finish: FinishMode,
    pub(super) pending_user: Option<(String, String)>,
}

/// 三个模式共用的只读入参。参数本来就多，打成一个包省得每处数位置。
#[derive(Clone, Copy)]
pub(crate) struct Round<'a> {
    pub(super) character_id: &'a str,
    pub(super) chat_id: &'a str,
    pub(super) author_note: Option<&'a str>,
    pub(super) regex_rules: &'a [RegexRule],
    pub(super) card: &'a CharacterCard,
}

/// 开流之后要攥着的全部状态。聊天快照会被后续阶段改写（追加回复、换 swipe），
/// 所以整份带走，而不是每一步重读磁盘。
pub(crate) struct Generation {
    pub(super) state: Arc<ApiState>,
    pub(super) engine: Arc<Engine>,
    pub(super) character_id: String,
    pub(super) chat_id: String,
    pub(super) regex_rules: Vec<RegexRule>,
    pub(super) card: CharacterCard,
    pub(super) chat: ChatFile,
    /// 本轮生效的玩家名（persona 绑定优先），代写时用来剪掉 `{{user}}:` 前缀。
    pub(super) user_name: String,
    pub(super) finish: FinishMode,
    /// 这一拍的导演调度；生成后写进 header 的变化卡也用它。
    pub(super) beat_contract: Option<super::beat::BeatContract>,
    /// 角色的长期目标，心智卡和收尾归档共用这一个来源。
    pub(super) actor_goal: Option<String>,
    pub(super) timed_world_info: dimworld_domain::TimedWorldInfo,
    /// 本轮实际激活的世界书 UID；收尾时带给前端执行 automationId。
    pub(super) activated_world_info: Vec<u64>,
    pub(super) prompt_tokens: usize,
    pub(super) auto_extract: bool,
    pub(super) auto_scene: bool,
    pub(super) started_at: std::time::Instant,
    pub(super) mode: GenerateMode,
    /// 互动小说模式：正文落盘前解析成场景/动作/对白节拍。
    pub(super) novel: bool,
    /// 持有到这一轮模型调用和收尾落盘结束；防止同一会话的两次生成互相覆盖。
    pub(super) _lease: Option<dimworld_store::ChatGenerationLease>,
    /// 开流前预扣的 token 额度，收尾记账后释放。
    pub(super) _quota: QuotaReservation,
}

/// SSE 帧的发送端。断开后发送失败，各阶段据此提前收摊。
pub(crate) type SseSender = mpsc::Sender<Result<Event, Infallible>>;
