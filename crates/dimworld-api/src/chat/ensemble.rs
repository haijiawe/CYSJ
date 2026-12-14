//! 群聊自由接话：玩家发一条，在场演员各自判断要不要开口。
//!
//! 和 `/generate` 的区别：那里一轮只选一个发言者；这里把玩家消息广播给一组
//! 演员，每人独立生成一份 `speak/pass` 草稿。每拍先选一个主接话人，再选
//! 至多两个接话人（一句 60 字以内的短接，不再是背景板式的动作）；被选中的
//! 演员拿同一份“拍前”上下文并发预取，谁也不知道
//! 避免多人同时写同一个 chat 文件。演员只负责自己的台词，世界状态仍只由
//! 导演写。

use super::*;
use dimworld_contract::SceneCastMember;
use dimworld_domain::{FloorEvent, GroupGenerationMode, TimedWorldInfo};
use dimworld_llm::{ChatDelta, ChatRequest, ChatUsage, InMessage, ModelPort};
use futures_util::FutureExt;
use futures_util::future::join_all;
use futures_util::stream::FuturesUnordered;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use tokio::time::sleep;

const DEFAULT_MAX_MESSAGES: usize = 4;
const MAX_MESSAGES: usize = 6;
#[allow(dead_code)]
const MAX_ACTOR_CALLS: usize = 4;
/// 十余人场景只让焦点簇进入模型调用；其余在场者作为背景簇记 pass。
const LARGE_CAST_THRESHOLD: usize = 8;
const MEDIUM_CAST_THRESHOLD: usize = 5;
const LARGE_CAST_FOCUS: usize = 3;
const MEDIUM_CAST_FOCUS: usize = 4;
/// 一条侧对话线程最多四句（A→B→A→B）；超过就不再自动续。
const MAX_THREAD_TURNS: usize = 4;
const FOCUS_KEY: &str = "dimworld_focus";
const ACTOR_MAX_TOKENS: u32 = 1600;
/// 接话位写一句 60 字以内的短话或一个动作，不需要完整回答的预算；
/// 思考模型会先吃掉一部分 token，预算给足才不会把正文截断。
const REACTION_MAX_TOKENS: u32 = 700;
/// 旁听反应超过这个时间就放弃，不能让一个慢演员拖住整拍。
const REACTION_TIMEOUT_SECS: u64 = 5;
/// 心智复盘不产生正文，只更新角色底色；单个角色超过这个时间就放弃，
/// 保留确定性归纳的旧卡，绝不把整拍拖到二十秒以上。
const MIND_JOB_BUDGET: Duration = Duration::from_secs(12);
/// 群聊演员必须尽快出正文；主模型如果是 high reasoning，单句要等十几秒。
/// 默认给演员换低延迟模型，部署时可用 DIMWORLD_ACTOR_MODEL 覆盖。
const DEFAULT_ACTOR_MODEL: &str = "workbuddy-ai/deepseek-v4.1-flash";

pub(super) fn actor_model() -> String {
    std::env::var("DIMWORLD_ACTOR_MODEL")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_ACTOR_MODEL.to_string())
}

const ENSEMBLE_RULES: &str = r#"[群聊接话规则]
这是多人在群里聊天，不是每句话都必须回。先判断你此刻要不要开口：
1. 被点名、被直接问到，或这件事碰到你在意、隐瞒、害怕的东西，才回。
2. 别人已经说了你想说的，可以不说；不想说就 pass。
3. 大多数时候只有一到两个人回。你只是在场、没有必须说的，就 pass；不要为了热闹开口。
4. 一次只写自己的一到三句短话，像在手机上打字。不要总结，不要解释，不要替别人说话。
5. 动作最多一句，不要每条都用括号开头；能直接说就直说。
6. 不要复述别人刚说过的话。
7. 你只知道角色卡和聊天里已经写明的事。不要替世界补新设定、新历史、新人物；不确定就说不确定，或者把话推回给别人。
8. 用“我”说话，不要用“她/他”指自己。
9. 你只能使用自己角色卡里明确属于你的物品和身体特征。不要拿别人的药箱、木剑、铜铃，也不要替别人做动作。
10. 如果玩家没有点你的名字，而另一个在场角色已经能回答，你默认 pass；只有你要纠正一个确定错误、阻止他暴露你的秘密，才插话；不要补充背景，不要抢答。
11. 玩家只是“哈哈 / 嗯 / 好 / 收到”这类短反应时，最多一个人接；其他人 pass，除非你要追问。
12. 你可以回玩家，也可以回另一个角色；`to` 写你要回的人名，不知道就留空。
13. 本轮有一个主接话人；他先开口。你会在 [本轮已说] 里看到同一轮前面的人说了什么；主接话人已经说了，你默认让话；他没开口，才轮到你判断。
14. 同一轮已经发生的话以 [本轮已说] 为准；不要和它矛盾，不要重复，也不要假装没听见。
15. 你只扮演当前角色一个人。只写自己的第一人称动作和台词；禁止写其他角色的动作、台词、心理或旁白，禁止用“他/她/他们”叙述别人。你不是旁白，也不是导演。
16. 正文最多 120 个汉字：最多一句动作加两句台词。不要写小说段落，不要写镜头、环境总结或别人的反应。
17. 聊天里 name 为“旁白”的消息是独立的环境/镜头层，不是角色。只把它当已经发生的画面，不要回复旁白，也不要模仿旁白口吻。
18. 旁白、镜头和视角是舞台层，不是你的知识来源；你只能依据自己在场看见、听见的部分说话，不能因为旁白写了就全知。
19. 只有当你确实要压低声音、只让某一个人听见时，才把 `aside` 设为 true，并在 `to` 写那个人；这个人可以是玩家或在场角色。`aside` 的话其他在场角色听不见。普通对话不要用 `aside`，否则会像在密谋。玩家明确说“低声 / 耳语 / 只让某人听见”时，这是舞台指令，必须落实为 `aside` 和 `to`，不能只在正文里写“压低声音”。但玩家只是在转述或追问“刚才某人低声说了什么”时，不是让你现在低声，不要因此把回复设成 `aside`。
20. 你没有收到的低声对话就是没听见，不要根据别人的提问补出内容、猜出原话或声称只听见几个字；可以承认没听见，或只描述你看见的神态和怀疑。
21. 不要写成小说对白：不要为了古风或文艺堆排比、对仗、比喻、金句；按角色身份说人话。真人会停顿、改口、没听清、答非所问、说半句话。
22. 先给即时反应，再考虑信息量；不要每条都解释动机、补背景、推进剧情。允许废话、沉默和没接住。
23. 不是被点名的人，只给一个即时反应：短句、一个动作，或对旁人低声一句；不要回答玩家的问题，不要抢答。
24. 同一个人连续说话时，句子长短要有变化；不要每次都完整、工整、像提前写好的台词。
25. 玩家说“你刚才说/提过 X”时，先对照聊天历史；找不到 X 就明确说“我没说过/你记错了”，不要为了圆场编一个自己没提过的人、事或承诺。
26. 玩家明确要求“你们几个/每个人各说一句、逐个回答、谁赞成谁反对”时，这不是可 pass 的旁听：被点到的一组人都要开口，在正文里给一句明确回答；不要用动作、沉默或“不归我答”代替。
27. 提示里的[剧情锚点账本]是硬事实，优先于聊天里任何模糊说法。账本里的地点、在场、道具归属和未结问题不能被改；你不知道就说不知道，不能编。
28. 玩家问“谁 / 什么 / 哪 / 什么时候 / 为什么 / 怎么”这类事实问题时，先给明确答案，再补动作或态度；不能只给一个动作、沉默、反问或换话题。答不了就明说“不知道/没看清/没听见”。
29. 不是你的道具，不能直接拿、提、递给第三个人；要拿必须先写对方松手、同意或交给你。你只能移动角色卡和账本明确属于你的东西。
30. 你的职责以内的事，按你的身份处理。你是执事、领队、掌门、管事，就不要像外人一样盘问自己人；也不要替别人做他职责内的决定。
31. 账本列出“上一拍连续性问题”时，这一轮必须修正；不能装没发生，也不能用一句“我不知道”把矛盾糊过去。
32. 账本没有的地点、物件和大事，不能当成既成事实。尤其是爆炸、死亡、灭门、大军这类不可逆事件，只有玩家明确说发生、或账本已经记录，才能写；否则只能作为猜测、传闻或提议，并马上回到本场主线。
33. 先看上一句是谁对谁说的。若是另一个角色对另一个角色说，你可以回那个人；不要一律把话头抢回玩家。没有你要接的线就 pass。
34. 你可以拒绝回答、岔开话题、起身走开或先做自己的事；但只能用正文表达，不要宣称场景切换、不要替别人决定、不要凭空改在场名单。
35. 不要借用其他角色的自称、口癖、方言或句式；只能使用你自己角色卡里的说话方式。别人独特的自称和口头禅不能变成你的口癖。
36. 不要每拍都用同一个身体动作开场。上一拍已经写过的姿态不要复述；直接接话，或换一个感官入口（听到、看到、碰到、闻到）。
37. 只有你这一拍真的移动到另一个地点，才填 `move_to`（例如“塔顶夹层”“锅炉房”）；留在原地、只是探头/看方向/挪半步，一律填空字符串。不要为了跟随玩家强行移动；你留在原地也可以继续回应，但不要写别处看见的事。

只输出 JSON，不要 markdown，不要在 JSON 外面解释：
{"speak":true,"text":"...","delay_ms":600,"to":"","aside":false,"turn_type":"full","move_to":""}
不想说就只输出：
{"speak":false}"#;

/// 场景镜头层。角色始终是自己的第一人称；这里控制旁白能知道多少、
/// 以及画面是贴着玩家还是可以切到别处。默认第一人称在场。
///
/// 实时演出只允许有限视角：第一人称在场、第三人称有限。第三人称全知
/// 会让镜头知道角色私有记忆和镜头外的事，只保留给回放/小说化，不进入
/// 正在发生的场景。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ScenePerspective {
    #[default]
    FirstPerson,
    ThirdLimited,
    ThirdOmniscient,
}

impl ScenePerspective {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::FirstPerson => "first_person",
            Self::ThirdLimited => "third_limited",
            Self::ThirdOmniscient => "third_omniscient",
        }
    }

    pub(crate) fn from_key(value: &str) -> Option<Self> {
        match value.trim() {
            "first_person" => Some(Self::FirstPerson),
            "third_limited" => Some(Self::ThirdLimited),
            "third_omniscient" => Some(Self::ThirdOmniscient),
            _ => None,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::FirstPerson => "第一人称在场",
            Self::ThirdLimited => "第三人称有限",
            Self::ThirdOmniscient => "第三人称全知",
        }
    }

    /// 全知镜头只用于回放/小说化，不参与正在发生的实时场景。
    pub(crate) fn is_replay_only(self) -> bool {
        matches!(self, Self::ThirdOmniscient)
    }
}

/// 实时场景的视角闸门：显式请求全知会被拒绝；旧会话 header 里的全知
/// 自动降为第三人称有限，避免打开旧场就报错。
fn resolve_live_perspective(
    requested: Option<ScenePerspective>,
    stored: ScenePerspective,
) -> Result<ScenePerspective, &'static str> {
    let perspective = requested.unwrap_or(stored);
    if perspective.is_replay_only() {
        if requested.is_some() {
            return Err(
                "实时场景不支持第三人称全知；请切到第一人称或第三人称有限。全知只用于回放/小说化。",
            );
        }
        return Ok(ScenePerspective::ThirdLimited);
    }
    Ok(perspective)
}

/// 一次演员输出的正式形态。`pass` 不进消息文件；另外三种都会落盘并带在消息里。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TurnType {
    #[default]
    Full,
    /// “嗯”“好”“哈哈”这类短反应；一轮最多两句，避免全员附和。
    Reaction,
    /// 只有动作/神态，没有台词。
    Nonverbal,
    Pass,
}

impl TurnType {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Reaction => "reaction",
            Self::Nonverbal => "nonverbal",
            Self::Pass => "pass",
        }
    }

    fn from_key(value: &str) -> Option<Self> {
        match value.trim() {
            "full" => Some(Self::Full),
            "reaction" => Some(Self::Reaction),
            "nonverbal" => Some(Self::Nonverbal),
            "pass" => Some(Self::Pass),
            _ => None,
        }
    }

    /// 模型没写 `turn_type` 时按正文推断；显式字段仍优先，但不允许
    /// 用 `reaction` 藏一整段话，或用 `nonverbal` 藏引号台词。
    fn resolve(explicit: Option<&str>, text: &str) -> Self {
        let text = text.trim();
        if text.is_empty() {
            return Self::Pass;
        }
        let inferred = infer_turn_type(text);
        match explicit.and_then(Self::from_key) {
            Some(Self::Pass) => Self::Full,
            Some(Self::Reaction) if inferred == Self::Full => Self::Full,
            Some(Self::Nonverbal) if inferred == Self::Full => Self::Full,
            Some(value) => value,
            None => inferred,
        }
    }
}

fn infer_turn_type(text: &str) -> TurnType {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return TurnType::Pass;
    }
    if is_nonverbal_text(trimmed) {
        return TurnType::Nonverbal;
    }
    let visible: String = trimmed.chars().filter(|ch| !ch.is_whitespace()).collect();
    if visible.chars().count() <= 4
        && !visible.contains(['？', '?'])
        && !visible.contains("说")
        && !visible.contains("问")
    {
        return TurnType::Reaction;
    }
    TurnType::Full
}

/// 非被点名者只能做“旁边的人”会做的事：极短插话、一个动作，或对旁人低声一句。
/// 这个上限是硬闸，防止模型用 `full` 或 `reaction` 偷偷写一整段回答。
fn reaction_only_allows(turn_type: TurnType, text: &str, has_aside: bool, required: bool) -> bool {
    let len = text.trim().chars().count();
    let action_led = text.trim_start().starts_with('（') || text.trim_start().starts_with('(');
    if required {
        // 被导演点名的旁听者要给一个“看得见”的反应。真人不会只回
        // 两个字，但也不会借机回答整段；60 字能容纳一个动作加半句话。
        return match turn_type {
            TurnType::Pass => false,
            TurnType::Nonverbal => len <= 60,
            TurnType::Reaction => len <= 60,
            TurnType::Full => {
                (if action_led { len <= 60 } else { len <= 44 }) || (has_aside && len <= 72)
            }
        };
    }
    match turn_type {
        TurnType::Pass => false,
        TurnType::Nonverbal => len <= 60,
        TurnType::Reaction => len <= 44,
        // 带括号动作的旁听反应可以到 60 字；纯说话仍然卡 40 字，
        // 防止模型借“反应”写一段没有动作的完整回答。
        TurnType::Full => {
            (if action_led { len <= 60 } else { len <= 40 }) || (has_aside && len <= 72)
        }
    }
}

/// 整条正文只由括号动作组成，才算非语言；括号里夹台词仍按完整发言。
fn is_nonverbal_text(text: &str) -> bool {
    let mut depth = 0usize;
    let mut outside = String::new();
    for ch in text.chars() {
        match ch {
            '（' | '(' => depth += 1,
            '）' | ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => outside.push(ch),
            _ => {}
        }
    }
    outside.trim().is_empty()
        && !text.contains(['“', '”', '"', '「', '」'])
        && text.chars().any(|ch| matches!(ch, '（' | '('))
}

const PERSPECTIVE_KEY: &str = "dimworld_perspective";

/// 视角跟着聊天文件走；旧会话没有这个字段时按第一人称处理。
pub(crate) fn perspective_from_header(chat: &ChatFile) -> ScenePerspective {
    chat.header
        .pointer("/chat_metadata/dimworld_perspective")
        .and_then(Value::as_str)
        .and_then(ScenePerspective::from_key)
        .unwrap_or_default()
}

pub(crate) fn set_perspective_in_header(chat: &mut ChatFile, perspective: ScenePerspective) {
    if !chat.header.is_object() {
        chat.header = json!({ "chat_metadata": {} });
    }
    let header = chat.header.as_object_mut().expect("header 已确保为对象");
    let metadata = header.entry("chat_metadata").or_insert_with(|| json!({}));
    if !metadata.is_object() {
        *metadata = json!({});
    }
    metadata
        .as_object_mut()
        .expect("chat_metadata 已确保为对象")
        .insert(PERSPECTIVE_KEY.into(), json!(perspective.as_str()));
}

fn focus_from_header(chat: &ChatFile) -> Vec<String> {
    chat.header
        .pointer("/chat_metadata/dimworld_focus")
        .and_then(Value::as_array)
        .map(|ids| {
            ids.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// 焦点簇跟着会话走。十余人场景下一轮仍从同一小簇里接话，
/// 不会每轮都随机换一批人，除非玩家点名了别人。
fn set_focus_in_header(chat: &mut ChatFile, focus: &[String]) -> bool {
    if focus.is_empty() || focus_from_header(chat) == focus {
        return false;
    }
    if !chat.header.is_object() {
        chat.header = json!({ "chat_metadata": {} });
    }
    let header = chat.header.as_object_mut().expect("header 已确保为对象");
    let metadata = header.entry("chat_metadata").or_insert_with(|| json!({}));
    if !metadata.is_object() {
        *metadata = json!({});
    }
    metadata
        .as_object_mut()
        .expect("chat_metadata 已确保为对象")
        .insert(FOCUS_KEY.into(), json!(focus));
    true
}

fn scene_focus_limit(cast_len: usize) -> usize {
    if cast_len >= LARGE_CAST_THRESHOLD {
        LARGE_CAST_FOCUS
    } else if cast_len >= MEDIUM_CAST_THRESHOLD {
        MEDIUM_CAST_FOCUS
    } else {
        cast_len
    }
}

/// 焦点簇 = 被点名的人 + 主接话人 + 上一句公开说话人 + 已保存焦点 + 权重高的人。
/// 背景簇不会进入模型调用，只记 pass；这样十余人不会变成十几个并发 Agent。
#[allow(clippy::too_many_arguments)]
fn select_scene_focus(
    cast_cards: &[(String, CharacterCard)],
    addressed_names: &[String],
    baton_id: &str,
    last_speaker: Option<&str>,
    saved_focus: &[String],
    group: &Group,
    user_input: &str,
    silence: &HashMap<String, i32>,
    limit: usize,
) -> Vec<String> {
    let mut focus: Vec<String> = Vec::new();
    let push = |id: &str, focus: &mut Vec<String>| {
        if focus.len() < limit
            && cast_cards.iter().any(|(cast_id, _)| cast_id == id)
            && !focus.iter().any(|known| known == id)
        {
            focus.push(id.to_string());
        }
    };
    for name in addressed_names {
        if let Some((id, _)) = cast_cards.iter().find(|(_, card)| &card.name == name) {
            push(id, &mut focus);
        }
    }
    push(baton_id, &mut focus);
    if let Some(last) = last_speaker {
        push(last, &mut focus);
    }
    // 没有新点名时保持原来的焦点簇，人物关系不会每轮重置。
    if addressed_names.is_empty() {
        for id in saved_focus {
            push(id, &mut focus);
        }
    }
    let mut rest: Vec<&(String, CharacterCard)> = cast_cards
        .iter()
        .filter(|(id, _)| !focus.iter().any(|known| known == id))
        .collect();
    rest.sort_by_key(|(id, card)| {
        std::cmp::Reverse(actor_priority(
            group,
            user_input,
            id,
            &card.name,
            0,
            last_speaker,
            silence.get(id).copied().unwrap_or(99),
        ))
    });
    for (id, _) in rest {
        if focus.len() >= limit {
            break;
        }
        focus.push(id.clone());
    }
    focus
}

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

struct SceneCast {
    cast: Vec<String>,
    present: Vec<String>,
}

#[derive(Clone)]
struct SceneActorPlan {
    id: String,
    name: String,
    card: CharacterCard,
    request: ChatRequest,
    timed_world_info: TimedWorldInfo,
    variables: std::collections::BTreeMap<String, Value>,
    user_name: String,
    prompt_tokens: usize,
    order: usize,
    priority: i32,
    /// 玩家点名了别人：这个角色只能给即时反应，不能回答玩家的问题。
    reaction_only: bool,
    /// 这一轮至少给一个反应；只落在非被点名的第一个人身上。
    reaction_required: bool,
    /// 主接话人专用：把已经流出的正文前缀广播给同拍后续演员。
    progress: Option<tokio::sync::watch::Sender<String>>,
    /// 这个演员这一拍的调度卡；落盘后要记进群聊的 per-actor 账本。
    beat_contract: Option<super::beat::BeatContract>,
}

/// 这一拍玩家在跟谁说话。`names` 为空且 `group` 为真，表示对着全场说。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct SceneAddressees {
    names: Vec<String>,
    group: bool,
    expects_reply: bool,
}

/// 玩家这一拍明确要求“低声只让某人听见”时，抽出来的舞台指令。
/// 模型偶尔只把“压低声音”写进正文、不填 `aside`，后端用这条指令兜底。
#[derive(Debug, Clone)]
struct StageAside {
    speaker: Option<String>,
    target: String,
}

struct ActorDraft {
    id: String,
    name: String,
    text: String,
    reasoning: String,
    delay_ms: u64,
    /// 演员自己声明的回话对象；只接受在场角色名或玩家名。
    reply_to: Option<String>,
    /// 只给 reply_to 听的低声道白；其他在场角色不会进入上下文。
    aside_to: Option<String>,
    turn_type: TurnType,
    timed_world_info: TimedWorldInfo,
    /// 群聊这一拍给这个演员排的牌；落盘时记进 per-actor 账本。
    beat_contract: Option<super::beat::BeatContract>,
    /// 演员本拍声明自己移动到的地点；空表示留在原地。
    move_to: Option<String>,
}

#[derive(Debug, Default)]
struct ActorDecision {
    speak: bool,
    text: String,
    delay_ms: u64,
    reply_to: Option<String>,
    aside: bool,
    turn_type: Option<String>,
    move_to: Option<String>,
}

/// 同一轮里已经落盘的一句，用来给后面的演员接话。
struct SaidLine {
    speaker_id: String,
    name: String,
    text: String,
    reply_to: Option<String>,
    aside_to: Option<String>,
    turn_type: TurnType,
    thread_id: Option<String>,
    /// 只有这些角色听见了；`None` 表示全场公开。
    earshot: Option<Vec<String>>,
}

enum ActorOutcome {
    Draft(Box<ActorDraft>),
    Passed,
    Failed(String),
}

#[derive(Debug, Clone)]
struct PrivateThread {
    id: String,
    next_id: String,
    other_id: String,
    other_name: String,
}

pub(crate) async fn generate_group_scene(
    State(state): State<Arc<ApiState>>,
    Path((group_id, chat_id)): Path<(String, String)>,
    Json(request): Json<GroupSceneRequest>,
) -> Result<impl IntoResponse, ApiError> {
    require_extension(&state, "groups")?;
    let started_at = std::time::Instant::now();
    let raw_input = request.user_input.trim();
    if raw_input.is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "用户输入不能为空"));
    }
    enforce_token_quota(&state).await?;
    // 群场景和单轮群聊共用同一把会话锁：`/generate` 与 `/scene`
    // 不能同时改同一个群 chat 的 header 和消息。
    let lease_group = group_id.clone();
    let lease_chat = chat_id.clone();
    let generation_lease = state
        .blocking(move |state| {
            state
                .engine
                .store
                .try_lock_generation("group", &lease_group, &lease_chat)
                .map_err(ApiError::from_store)
        })
        .await?
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::CONFLICT,
                "这个群聊正在生成，请等当前回复完成后再试",
            )
        })?;

    let group = state
        .engine
        .store
        .load_group(&group_id)
        .map_err(ApiError::from_store)?;
    let mut chat = state
        .engine
        .store
        .load_group_chat(&group_id, &chat_id)
        .map_err(ApiError::from_store)?;
    backfill_group_speakers(&state, &group, &mut chat);
    // 视角是会话级配置：前端显式传了就先落 header，旁白和演员共用同一套。
    // 实时场景拒绝全知；旧 header 里的全知自动降为第三人称有限。
    let requested_perspective = request.perspective;
    let stored_perspective = perspective_from_header(&chat);
    let perspective = resolve_live_perspective(requested_perspective, stored_perspective)
        .map_err(|message| ApiError::new(StatusCode::BAD_REQUEST, message))?;
    if perspective != stored_perspective {
        set_perspective_in_header(&mut chat, perspective);
        state
            .engine
            .store
            .save_group_chat(&group_id, &chat_id, &chat)
            .map_err(ApiError::from_store)?;
    }
    // 旁白和演员并发生成：旁白只写镜头，不该让这一拍先等它三五秒。
    // 这里先留一份拍前快照，等 SSE 发完 scene_start 后再让旁白任务
    // 把正文补成 scene_narration；落盘在演员结束后统一做。
    let narrator_requested = request.narrate_before;
    let narrator_group = group.clone();
    let narrator_scene_key = group
        .scene_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(group.name.trim())
        .to_string();
    let rules = state
        .engine
        .store
        .load_regex_rules()
        .map_err(ApiError::from_store)?;
    let user_input = apply_regex_rules(&rules, raw_input, RegexTarget::UserInput);
    // 群聊也按玩家明确的移动推进场景；单聊和群聊共用同一套地点规则。
    // 玩家离开旧地点时，先把还没单独定位的成员钉在旧地点；谁在本拍
    // 回复里声明 move_to，谁才跟过去，这样才可能出现“艾达留齿轮室、
    // 霍恩跟去塔顶”的分头行动。
    let previous_scene = chat
        .scene_state()
        .map(|state| state.location.trim().to_string())
        .filter(|value| !value.is_empty())
        .or_else(|| {
            group
                .scene_name
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(ToOwned::to_owned)
        })
        .unwrap_or_default();
    let mut scene_shift = scene::apply_user_scene_cue_shift(&mut chat, &user_input);
    if let Some(shift) = scene_shift.as_mut()
        && shift.from.trim().is_empty()
    {
        shift.from = previous_scene.clone();
    }
    if let Some(shift) = &scene_shift {
        scene::pin_actors_to_location(&mut chat, &group.members, &shift.from);
        // 换场推进了故事时钟：到点的世界节拍当场落地，演员这一拍就能看见。
        director::drain_due_beats(&mut chat);
    }
    // 玩家自己不移动、只派遣别人时 `scene_shift` 是 None；这时仍然要
    // 执行跟随/留守调度，否则“让霍恩去塔顶，我留在齿轮室”会被漏掉。
    let actors: Vec<(String, String)> = group
        .members
        .iter()
        .filter_map(|id| {
            state
                .engine
                .store
                .load_character(id)
                .ok()
                .map(|card| (id.clone(), card.name))
        })
        .collect();
    // 新会话第一次生成时 header 里还没有 scene_state；如果这时玩家一开口
    // 就“霍恩去塔顶、艾达去回廊”，apply_follow_cue 会因为拿不到场景直接
    // 放弃，导致第一拍的派遣全部丢失。先用群场景名补一个最小场景。
    if chat.scene_state().is_none() && !previous_scene.is_empty() {
        let scene = dimworld_domain::SceneState {
            location: previous_scene.clone(),
            ..Default::default()
        };
        chat.set_scene_state(&scene);
    }
    scene::apply_follow_cue(&mut chat, &user_input, &actors);

    let private_to = request
        .private_to
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(ToOwned::to_owned);
    if let Some(target) = private_to.as_deref() {
        if !group.contains_member(target) {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "悄悄话对象不在这个群聊里",
            ));
        }
        if group.is_member_disabled(target) {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "悄悄话对象已被静音，请先取消静音",
            ));
        }
    }

    // 上一轮导演的舞台注在下一轮开场时交给演员；取走后 header 会变，
    // 后面保存用户消息时一起落盘。
    let pending_note = director::take_pending_note(&mut chat);
    // 主拍只允许玩家当前地点的人接话。刚离开的旧地点不再塞进主上下文：
    // 那里的人走离场分线，由 `generate_offscreen_tick` 单独推进。否则玩家
    // 已经站在齿轮室，锅炉房的人还会在主镜头里回答，两个地点就串线了。
    let allowed_locations: Vec<String> = {
        let mut locations = Vec::new();
        if let Some(state) = chat.scene_state()
            && !state.location.trim().is_empty()
        {
            locations.push(state.location.trim().to_string());
        }
        locations
    };
    let scene_cast = resolve_scene_cast(
        &state,
        &group,
        &chat,
        &request.speaker_ids,
        private_to.as_deref(),
        &allowed_locations,
    )?;
    let cast = scene_cast.cast;
    let present_ids = scene_cast.present;
    // `/scene` 永远按“每个演员一份自己的卡”走，不继承群的 append 设置；
    // 否则 23 个 append 开局在这个端点上又会把三张卡合并进一个人。
    let mut scene_group = group.clone();
    scene_group.generation_mode = GroupGenerationMode::Swap;
    let last_speaker = last_public_speaker(&chat);
    let max_messages = request
        .max_messages
        .unwrap_or(DEFAULT_MAX_MESSAGES)
        .clamp(1, MAX_MESSAGES);
    // 群聊不是圆桌轮流表态。先判断玩家在跟谁说话，再决定谁拿第一拍；
    // 只有被点名/被指代的人必须回，其他人默认让话。
    let mut cast_cards = Vec::with_capacity(cast.len());
    for id in &cast {
        let card = state
            .engine
            .store
            .load_character(id)
            .map_err(ApiError::from_store)?;
        cast_cards.push((id.clone(), card));
    }
    let actor_names: Vec<String> = cast_cards
        .iter()
        .map(|(_, card)| card.name.clone())
        .collect();
    let actor_ids_by_name: Vec<(String, String)> = cast_cards
        .iter()
        .map(|(id, card)| (card.name.clone(), id.clone()))
        .collect();
    // 低声话的听众不一定在 cast 里（例如只让旁边沉默的第三人听见），
    // 所以听觉范围要用“在场所有人”的名字表，而不只是本轮可能开口的人。
    let mut present_ids_by_name = actor_ids_by_name.clone();
    for id in &present_ids {
        if present_ids_by_name
            .iter()
            .any(|(_, known_id)| known_id == id)
        {
            continue;
        }
        if let Ok(card) = state.engine.store.load_character(id) {
            present_ids_by_name.push((card.name, id.clone()));
        }
    }
    let present_names: Vec<String> = present_ids_by_name
        .iter()
        .map(|(name, _)| name.clone())
        .collect();
    // 这一拍的剧情锚点账本：先审计上一拍，再把玩家这一句里明确的未结问题
    // 登记进来。账本会跟聊天 header 一起保存，演员和旁白共用。
    let turn_index = chat
        .messages
        .iter()
        .filter(|message| message.is_user)
        .count()
        + 1;
    let ledger = super::continuity::SceneLedger::prepare(
        &group,
        &chat,
        &cast_cards,
        &present_names,
        &user_input,
        turn_index,
        private_to.is_some(),
    );
    let narrator_location = chat
        .scene_state()
        .map(|state| state.location.trim().to_string())
        .unwrap_or_default();
    let narrator_is_split = chat
        .scene_state()
        .map(|state| {
            state
                .actor_locations
                .values()
                .any(|location| !dimworld_domain::same_place(location, &state.location))
        })
        .unwrap_or(false);
    let mut ledger_narrator_text = ledger.render_for_narrator();
    if narrator_is_split && !narrator_location.is_empty() {
        ledger_narrator_text.push_str(&format!(
            "\n[分地点·硬约束] 玩家当前在「{}」。其他角色各自在别的地点，你看不到他们做了什么。旁白只能写玩家所在地点的可见、可听事实；不得写其他地点的动作、道具、对话或结果，也不得写“与此同时/另一边”。远处只能写玩家能听到的模糊声响。",
            narrator_location
        ));
    }
    let ledger_blocking = private_to.is_none() && ledger.has_blocking_issue(turn_index);
    ledger.apply_to_chat(&mut chat);
    let last_actor_name = last_speaker.as_ref().and_then(|id| {
        cast_cards
            .iter()
            .find(|(speaker_id, _)| speaker_id == id)
            .map(|(_, card)| card.name.clone())
    });
    let addressees =
        resolve_scene_addressees(&user_input, &actor_names, last_actor_name.as_deref());
    // “多人接话”是允许，不是强制。单个被点名/被“你”指代时，
    // 即使前端或调试参数传了 force_multi，也只让这个人先回。
    let multi_mode = addressees.group
        || addressees.names.len() > 1
        || (request.force_multi && addressees.names.is_empty());
    let must_reply = addressees.expects_reply || ledger_blocking;
    let short_reaction =
        addressees.names.is_empty() && !addressees.group && is_short_reaction(&user_input);
    // 这一拍之前每个人已经多久没开口：久未发言的人在焦点簇和接话位里加权，
    // 避免十轮下来只有两三个人轮流说话。
    let silence = silence_turns_by_speaker(&chat, &cast);
    let fallback_baton = cast_cards
        .iter()
        .enumerate()
        .max_by_key(|(order, (id, card))| {
            actor_priority(
                &group,
                &user_input,
                id,
                &card.name,
                *order,
                last_speaker.as_deref(),
                silence.get(id).copied().unwrap_or(99),
            )
        })
        .map(|(_, (id, card))| (id.clone(), card.name.clone()))
        .unwrap_or_else(|| (cast[0].clone(), cast[0].clone()));
    let (baton_id, baton_name) = addressees
        .names
        .first()
        .and_then(|name| {
            cast_cards
                .iter()
                .find(|(_, card)| &card.name == name)
                .map(|(id, card)| (id.clone(), card.name.clone()))
        })
        .unwrap_or(fallback_baton);
    let note = super::generate::append_author_note(
        Some(&ensemble_author_note(
            pending_note.as_deref(),
            private_to.is_some(),
            multi_mode,
            perspective,
        )),
        request.author_note.as_deref(),
    )
    .unwrap_or_default();
    // 十余人不能每轮把全场都塞进模型：只选一个焦点簇。被点名的人全部保留，
    // 再留主接话人、上一句说话人和会话里已经稳定的焦点。
    let saved_focus = focus_from_header(&chat);
    let focus_limit = scene_focus_limit(cast_cards.len())
        .max(addressees.names.len() + usize::from(!addressees.names.is_empty()))
        .max(1);
    let focus_ids = select_scene_focus(
        &cast_cards,
        &addressees.names,
        &baton_id,
        last_speaker.as_deref(),
        &saved_focus,
        &group,
        &user_input,
        &silence,
        focus_limit,
    );

    let explicit_speakers = !request.speaker_ids.is_empty();
    // 被点名的人回答；另外挑一个最该有反应的人，要求他至少给一个
    // 短反应或动作。只要求一个人，不搞全员表态。
    let reaction_anchor_id =
        if !explicit_speakers && !addressees.names.is_empty() && !short_reaction {
            cast_cards
                .iter()
                .filter(|(id, card)| {
                    focus_ids.iter().any(|focus_id| focus_id == id)
                        && !addressees.names.iter().any(|name| name == &card.name)
                })
                .max_by_key(|(id, card)| {
                    actor_priority(
                        &group,
                        &user_input,
                        id,
                        &card.name,
                        0,
                        last_speaker.as_deref(),
                        silence.get(id).copied().unwrap_or(99),
                    )
                })
                .map(|(id, _)| id.clone())
        } else {
            None
        };

    let mut plans = Vec::with_capacity(focus_ids.len());
    let mut planned_ids: HashSet<String> = HashSet::new();
    let mut planned_names: HashSet<String> = HashSet::new();
    // 群聊提醒由预设控制；空值沿用下面的内置地板控制文案。
    let group_nudge = state
        .engine
        .effective_preset(&chat)
        .group_nudge_prompt
        .trim()
        .to_string();
    // 群聊导演排每个角色时，要知道同场其他人这一拍想要什么，
    // 否则三个人会同时去抢同一件事。这里只给名字和一句欲望，不给别人的秘密。
    let roster_note = cast_cards
        .iter()
        .filter(|(id, _)| focus_ids.iter().any(|focus_id| focus_id == id))
        .map(|(id, card)| match super::beat::group_latest(&chat, id) {
            Some(contract) if !contract.want.trim().is_empty() => {
                format!("- {}：{}", card.name.trim(), contract.want.trim())
            }
            _ => format!("- {}：这一拍还没有明确的欲望", card.name.trim()),
        })
        .collect::<Vec<_>>()
        .join("\n");
    for (order, (speaker_id, card)) in cast_cards.into_iter().enumerate() {
        if !focus_ids.iter().any(|id| id == &speaker_id) {
            continue;
        }
        // 旧群数据里可能有重复成员卡；同一个 id 或同一个名字只能生成一个
        // 演员计划，否则会同时开两行同名气泡、落两条重复台词。
        let display_name = card.name.trim().to_string();
        if !planned_ids.insert(speaker_id.clone()) || !planned_names.insert(display_name) {
            continue;
        }
        let is_baton = speaker_id == baton_id;
        // 点名场景里，没被点到的人只允许给一个即时反应。这样既不会
        // 全员抢答，也不会把另外两个人变成完全不存在的背景板。
        let is_addressed =
            addressees.names.is_empty() || addressees.names.iter().any(|name| name == &card.name);
        let reaction_only = !explicit_speakers && !addressees.names.is_empty() && !is_addressed;
        let reaction_required =
            reaction_only && reaction_anchor_id.as_deref() == Some(speaker_id.as_str());
        let actor_input = apply_character_regex_scripts(&card, &user_input, RegexTarget::UserInput);
        let actor_note = actor_baton_note(
            &note,
            is_baton,
            &baton_name,
            multi_mode,
            must_reply,
            reaction_only,
            reaction_required,
        );
        // 每个演员只拿与自己有关的因果边、自己知道的私密事实和当前计划。
        let actor_ledger =
            ledger.render_for_actor_named(&speaker_id, &card.name, private_to.is_some());
        let actor_note = if actor_ledger.trim().is_empty() {
            actor_note
        } else {
            format!("{actor_ledger}\n\n{actor_note}")
        };
        // 导演的时钟/线索/目标要变成这一拍的压力，不能只留在导演状态里。
        // 接话位只给账本事实，不再塞整套压力，否则 60 字的即时反应会被
        // 目标、时钟、代价挤满，变成第二个主发言者。
        let actor_note = if reaction_only {
            actor_note
        } else if let Some(pressure) = director::story_pressure_note(&chat) {
            format!("{pressure}\n\n{actor_note}")
        } else {
            actor_note
        };
        let actor_note = {
            let constraints = ledger.actor_constraints(&card.name);
            if constraints.trim().is_empty() {
                actor_note
            } else {
                format!("{constraints}\n\n{actor_note}")
            }
        };
        let actor_note = if group_nudge.is_empty() {
            actor_note
        } else {
            format!("{actor_note}\n\n{group_nudge}")
        };
        // 角色自己的长期目标与暗线前情只给本人，不进入其他演员上下文。
        let actor_note = if let Some(goal) = super::generate::actor_goal_note(&state, &speaker_id) {
            format!("{actor_note}\n\n{goal}")
        } else {
            actor_note
        };
        let actor_note = if let Some(offscreen) = director::offscreen_for(&chat, &card.name) {
            format!("{actor_note}\n\n{offscreen}")
        } else {
            actor_note
        };
        // 每个演员只看自己听得见的历史；低声话不会进入旁听者的上下文。
        // 同时按地点过滤：分头行动后，别的地点的消息不进入他的提示词。
        let mut heard_chat = chat_for_listener(&chat, &speaker_id);
        scene::localize_scene_for_actor(&mut heard_chat, &speaker_id);
        let local_memory = local_memory_notes(&heard_chat);
        let actor_location = scene::actor_location(&chat, &speaker_id);
        let actor_present_ids =
            scene::actors_at_same_location(&chat, &group.members, &speaker_id, &present_ids);
        let mut actor_group = scene_group.clone();
        if !actor_location.trim().is_empty() {
            actor_group.scene_name = Some(actor_location.clone());
        }
        let actor_note = if actor_location.trim().is_empty() {
            actor_note
        } else {
            format!(
                "{actor_note}\n\n[你此刻所在地点] {actor_location}。你只知道这个地点里发生的事；别的地点的人说了什么、做了什么，你不能引用，也不能当成自己看见的。"
            )
        };
        let actor_note = actor_voice_note(
            &actor_note,
            &heard_chat,
            &speaker_id,
            is_baton,
            reaction_only,
        );
        // 群聊里每个角色也有一张自己的牌：先给他看自己前几拍的调度，
        // 再让导演为这一拍排一张新的。接话位只做短反应，不值得多跑一次规划。
        let mut actor_note = actor_note;
        if let Some(memory) = super::beat::group_actor_note(&chat, &speaker_id) {
            actor_note = format!("{actor_note}\n\n{memory}");
        }
        // 群聊也要有“心里”：秘密、怕的东西、对这个人的态度。
        // 心智卡只用已经通过的账本，不预支本拍还没发生的变化。
        let actor_goal = state
            .engine
            .store
            .load_actor(&speaker_id)
            .ok()
            .map(|actor| actor.goal.trim().to_string())
            .filter(|goal| !goal.is_empty());
        if let Some(mind) = super::mind::actor_note(
            &heard_chat,
            &speaker_id,
            &card.name,
            None,
            actor_goal.as_deref(),
        ) {
            actor_note = format!("{actor_note}\n\n{mind}");
        }
        let beat_contract =
            if state.engine.config.beat_plan && !reaction_only && !user_input.trim().is_empty() {
                super::beat::plan_group(
                    &state,
                    &card,
                    &heard_chat,
                    &user_input,
                    Some(&actor_note),
                    &speaker_id,
                    &roster_note,
                )
                .await
            } else {
                None
            };
        if let Some(contract) = beat_contract.as_ref() {
            actor_note = format!("{actor_note}\n\n{}", contract.render_actor_note());
        }
        // 旁听者只做一个即时反应，不需要拉整套长期记忆；少一次检索、
        // 少几千 token 的上下文，首字和落盘都会更快。
        let memory = if reaction_only {
            MemoryBundle::default()
        } else {
            recall_group_memory_bundle(&state, &scene_group, &chat_id, &speaker_id, &actor_input)
                .await
        };
        let build = state
            .engine
            .build_group_context_with_memory(GroupContextInput {
                group: &actor_group,
                speaker_id: &speaker_id,
                chat: &heard_chat,
                user_input: &actor_input,
                author_note: Some(&actor_note),
                continue_mode: false,
                extra_memory: &local_memory,
                vectorized_world_info: &[],
                memory: if reaction_only { None } else { Some(&memory) },
                present_ids: Some(&actor_present_ids),
            })
            .map_err(ApiError::from_engine)?;
        let mut chat_request = state.engine.chat_request_for(&build);
        let actor_budget = if reaction_only {
            REACTION_MAX_TOKENS
        } else {
            ACTOR_MAX_TOKENS
        };
        chat_request.max_tokens = Some(actor_budget);
        // 每个角色可以单独指定模型和思路强度；没指定才回落全局演员模型/
        // 会话预设。这里不再强制 low，也不补全局 high——思考强度交给
        // 角色自己选；未选时不发送 reasoning_effort。
        let actor_profile = state.engine.store.load_actor(&speaker_id).ok();
        let selected_model = actor_profile
            .as_ref()
            .and_then(|actor| actor.model.clone())
            .map(|model| model.trim().to_string())
            .filter(|model| !model.is_empty())
            .unwrap_or_else(actor_model);
        let selected_effort = actor_profile
            .as_ref()
            .and_then(|actor| actor.reasoning_effort.clone())
            .map(|effort| effort.trim().to_string())
            .filter(|effort| !effort.is_empty());
        chat_request.model = selected_model;
        if let Some(effort) = selected_effort {
            chat_request.reasoning_effort = Some(effort);
        }
        let card_name = card.name.clone();
        plans.push(SceneActorPlan {
            id: speaker_id.clone(),
            name: card_name.clone(),
            card,
            request: chat_request,
            timed_world_info: build.plan.timed_world_info.clone(),
            variables: build.chat.variables(),
            user_name: build.settings.user_name.clone(),
            prompt_tokens: build.plan.stats.total_tokens,
            order,
            priority: actor_priority(
                &group,
                &user_input,
                &speaker_id,
                &card_name,
                order,
                last_speaker.as_deref(),
                silence.get(&speaker_id).copied().unwrap_or(99),
            ),
            reaction_only,
            reaction_required,
            progress: None,
            beat_contract,
        });
    }

    // 群场景一次可能调用多个演员；按“每个演员的 prompt + 输出预算”一起预扣，
    // 避免只做一次便宜的已用量检查，三个并发模型调用一起穿透配额。
    let scene_estimate = plans
        .iter()
        .map(|plan| {
            plan.prompt_tokens as u64
                + plan
                    .request
                    .max_tokens
                    .unwrap_or(ACTOR_MAX_TOKENS)
                    .min(ACTOR_MAX_TOKENS) as u64
        })
        .sum();
    let quota = reserve_token_quota_for(&state, scene_estimate).await?;
    let addressed_names = addressees.names.clone();
    let cast_json: Vec<SceneCastMember> = plans
        .iter()
        .map(|plan| SceneCastMember {
            id: plan.id.clone(),
            name: plan.name.clone(),
        })
        .collect();
    let user_name = plans[0].user_name.clone();
    let user_name_for_task = user_name.clone();
    // 玩家明确说“只让某人听见”时，模型偶尔只把低声写进正文。
    // 这里把舞台指令抽出来，等演员落盘时作为 aside 兜底。
    let stage_aside =
        requested_aside_target(&user_input, &present_names, &user_name).and_then(|target| {
            let explicit_speaker = if request.speaker_ids.len() == 1 {
                actor_ids_by_name
                    .iter()
                    .find(|(_, id)| id == &request.speaker_ids[0])
                    .map(|(name, _)| name.clone())
            } else {
                None
            };
            let speaker = explicit_speaker
                .or_else(|| {
                    first_mentioned(&user_input, &actor_names).filter(|name| name != &target)
                })
                .unwrap_or_else(|| baton_name.clone());
            (speaker != target).then_some(StageAside {
                speaker: Some(speaker),
                target,
            })
        });
    let next_variables = plans[0].variables.clone();
    let timed_world_info = plans[0].timed_world_info.clone();
    let mut saved = chat;
    if pending_note.is_some() || saved.variables() != next_variables {
        saved.set_variables(&next_variables);
    }
    set_focus_in_header(&mut saved, &focus_ids);
    let mut user_message = ChatMessage::user(user_name, user_input.clone());
    if let Some(target) = private_to.as_deref() {
        user_message.set_visibility(true, &[target.to_string()]);
    }
    // 舞台指令本身也带着低声内容。若只把演员回复标成 aside，
    // 玩家的指令仍会以公开消息进入其他人的上下文，等于当场泄密。
    if let Some(stage) = stage_aside.as_ref() {
        let speaker_id = stage.speaker.as_deref().and_then(|name| {
            present_ids_by_name
                .iter()
                .find(|(known_name, _)| known_name == name)
                .map(|(_, id)| id.clone())
        });
        if let Some(speaker_id) = speaker_id {
            let earshot = aside_earshot(
                &speaker_id,
                &stage.target,
                &present_ids_by_name,
                &user_name_for_task,
            );
            if let Some(earshot) = earshot {
                set_message_earshot(&mut user_message, None, Some(&earshot));
            }
        }
    }
    set_message_present(&mut user_message, &present_ids);
    let user_location = saved
        .scene_state()
        .map(|state| state.location.trim().to_string())
        .unwrap_or_default();
    if let Some(shift) = scene_shift.as_ref() {
        scene::set_message_location_with_also(
            &mut user_message,
            &user_location,
            std::slice::from_ref(&shift.from),
        );
    } else {
        scene::set_message_location(&mut user_message, &user_location);
    }
    dimworld_core::story_time::stamp_story_days(&mut saved.messages);
    dimworld_core::story_time::stamp_next(&saved.messages, &mut user_message);
    saved.messages.push(user_message);
    let user_message_index = saved.messages.len() - 1;
    saved.set_timed_world_info(&timed_world_info);
    state
        .engine
        .store
        .save_group_chat(&group_id, &chat_id, &saved)
        .map_err(ApiError::from_store)?;
    let mut message_count = saved.messages.len();
    // turn_index 在准备剧情账本时已经算好；这里不再按保存后的消息重算，
    // 避免账本审计的轮次和导演/线程的轮次错位。
    // 导演只读这一拍的拍前快照；等演员都结束后再启动。导演是下一拍的
    // 舞台注，不该和主回答抢同一个模型网关。
    let director_snapshot = saved.clone();
    let base_thread_id = format!("turn-{turn_index}");
    // 侧对话续写只用焦点簇里已经建好的演员上下文，不再为背景角色生成。
    let thread_plan_pool = plans.clone();
    let focus_ids_for_task = focus_ids.clone();

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);
    let engine = state.engine.clone();
    let model = state.engine.model.clone();
    let rules_for_tasks = rules.clone();
    let group_id_for_task = group_id.clone();
    let chat_id_for_task = chat_id.clone();
    let state_for_task = state.clone();
    let private_for_task = private_to.clone();
    let is_private_scene = private_to.is_some();
    let narrator_focus_for_task = if is_private_scene {
        "本轮是私密低声对话：只写旁人能看见的细微动作或环境变化，不写说话内容，不重复上一拍布景。"
            .to_string()
    } else {
        user_input.clone()
    };
    let director_group_for_task = group.clone();
    let offscreen_group_for_task = group.clone();
    let director_input_for_task = user_input.clone();
    let present_ids_for_task = present_ids.clone();
    let present_names_for_tick = present_names.clone();
    let actor_ids_for_task = present_ids_by_name.clone();
    let stage_aside_for_task = stage_aside.clone();
    let baton_id_for_task = baton_id.clone();
    let baton_name_for_task = baton_name.clone();
    let max_messages_for_task = max_messages;
    let collective_for_task = wants_collective_reply(&user_input);
    let multi_mode_for_task = multi_mode;
    let base_thread_id_for_task = base_thread_id.clone();
    let turn_index_for_task = turn_index;
    let thread_plan_pool_for_task = thread_plan_pool;
    let force_all_attempts = !request.speaker_ids.is_empty();

    // 旁白任务只生成正文，不先写 chat。它要等 scene_start 发出去后才
    // 允许发 scene_narration，保证前端先拿到这一拍的演员名单。
    let (narrator_task, narrator_gate) = if narrator_requested {
        let narrator_state = state.clone();
        let narrator_chat_id = chat_id.clone();
        let narrator_tx = tx.clone();
        let narrator_ledger = ledger_narrator_text.clone();
        let narrator_local_chat = chat_for_location(&saved, &user_location);
        let (gate_tx, gate_rx) = tokio::sync::oneshot::channel::<()>();
        let handle = tokio::spawn(async move {
            match tokio::time::timeout(
                Duration::from_secs(20),
                super::narrator::generate_scene_narrator_text(
                    &narrator_state,
                    &narrator_group,
                    &narrator_local_chat,
                    &narrator_focus_for_task,
                    Some(&narrator_ledger),
                    Some(perspective),
                ),
            )
            .await
            {
                Ok(Ok((text, camera, usage))) => {
                    if let Some(usage) = usage {
                        crate::record_generation_usage_tokens(
                            &narrator_state.engine,
                            "group_narrator",
                            "旁白",
                            &narrator_chat_id,
                            usage.prompt_tokens,
                            usage.completion_tokens,
                            usage.cached_tokens,
                        )
                        .await;
                    }
                    let _ = gate_rx.await;
                    send_event(
                        &narrator_tx,
                        StreamEvent::SceneNarration {
                            text: text.clone(),
                            camera: camera.clone(),
                        },
                    )
                    .await;
                    Some((text, camera))
                }
                Ok(Err(err)) => {
                    tracing::warn!(error = ?err, "开场旁白生成失败，继续演员接话");
                    None
                }
                Err(_) => {
                    tracing::warn!("开场旁白超时，继续演员接话");
                    None
                }
            }
        });
        (Some(handle), Some(gate_tx))
    } else {
        (None, None)
    };

    tokio::spawn(async move {
        // 租约和整轮 token 预扣都活到最后一个演员、导演和 Done 帧结束。
        let _generation_lease = generation_lease;
        send_event(
            &tx,
            StreamEvent::SceneStart {
                cast: cast_json,
                narrator: None,
            },
        )
        .await;
        if tx.is_closed() {
            return;
        }
        if let Some(gate) = narrator_gate {
            let _ = gate.send(());
        }

        // 主接话人排第一，点名者优先；并发预取已经让这一拍的人同时开口，
        // 这里只负责按优先级把结果落盘，避免多个演员同时写同一个 chat 文件。
        let mut plans = plans;
        let baton_pos = plans
            .iter()
            .position(|plan| plan.id == baton_id_for_task)
            .unwrap_or(0);
        let baton_plan = plans.remove(baton_pos);
        let mut attempts = Vec::with_capacity(plans.len() + 1);
        attempts.push(baton_plan);
        plans.sort_by(|a, b| b.priority.cmp(&a.priority).then(a.order.cmp(&b.order)));
        attempts.extend(plans);
        if !addressed_names.is_empty() {
            // 点名时把被点名的人排到最前，避免 max_messages 很小
            // 时先轮到主接话人、被点名的人反而没机会。
            attempts.sort_by_key(|plan| !addressed_names.iter().any(|name| name == &plan.name));
        }
        let full_limit = if force_all_attempts {
            max_messages_for_task
        } else if short_reaction {
            // “嗯 / 哈哈 / 收到”这类短反应最多一个人接，避免全员刷存在感。
            max_messages_for_task.min(1)
        } else if collective_for_task {
            // 玩家明确要求“你们几个各说一句 / 谁赞成谁反对”时，
            // 这是定向提问，不再按默认的两人上限截断。
            max_messages_for_task.min(3)
        } else if multi_mode_for_task {
            // 多人接话：一个主接话人完整回答，其余名额留给短接，
            // 不再让两个人各写一整段变成圆桌表态。
            1
        } else {
            match addressed_names.len() {
                // 普通陈述句也让一个人主答、至多两人短接，群里才有回应感。
                0 => 1,
                n => max_messages_for_task.min(n),
            }
        };
        // 短接位也要算进“这一拍说完没有”的截断；只按 full_limit 截断
        // 会把已经并发生成好的第二个人记成 pass，屏幕上又只剩一个人。
        let reaction_limit = if !force_all_attempts && !short_reaction {
            max_messages_for_task.saturating_sub(full_limit).min(2)
        } else {
            0
        };

        // 同一拍不再让一个演员说完再问下一个。一个主接话人加最多两个
        // 旁听者同时生成：他们共享同一份“拍前”上下文，各自只给即时反应。
        // 这样屏幕上会同时出现多个人的思考和正文，而不是一段接一段的独白。
        let mut parallel_enabled = false;
        let mut parallel_ids: HashSet<String> = HashSet::new();
        let mut prefetched_started: HashSet<String> = HashSet::new();
        let mut prefetched: HashMap<String, ActorOutcome> = HashMap::new();
        // 预取任务保持到主循环结束：谁先完成谁先落盘，不能等最慢的
        // 旁听者把主接话人的正文一起压住。
        let mut pending: FuturesUnordered<
            futures_util::future::BoxFuture<'static, (String, ActorOutcome)>,
        > = FuturesUnordered::new();

        if !short_reaction && attempts.len() >= 2 {
            let force_all_parallel = force_all_attempts;
            let full_slots: usize = if force_all_parallel {
                attempts.len()
            } else if collective_for_task {
                attempts.len().min(3)
            } else if addressed_names.len() > 1 {
                // 被点名的每个人都该完整回答，不能只给一个短反应。
                addressed_names.len().min(3)
            } else {
                // 其余情况固定一个主接话人；其他人只做 60 字以内短接。
                1
            };
            let mut selected: Vec<usize> = Vec::new();
            if force_all_parallel {
                // 玩家显式指定了 speaker_ids：每个被指定的人都要回答，
                // 但他们也是同一拍同时开口，不该退回一个人说完再下一个。
                selected.extend(0..attempts.len());
            } else {
                for (index, plan) in attempts.iter().enumerate() {
                    if !plan.reaction_only && selected.len() < full_slots {
                        selected.push(index);
                    }
                }
            }
            if selected.is_empty() {
                selected.push(0);
            }
            let primary_count = selected.len();
            let max_reactions = if force_all_parallel {
                0
            } else if addressed_names.is_empty() {
                2
            } else {
                // 点名两个人时，再拉两个旁听者就会变成“在场全员各回一条”。
                // 一个旁听者足够让画面有层次。
                1
            };
            // 不是玩家明确要求“各自说”，一场最多三个人开口；否则四人场
            // 很容易变成圆桌轮流表态。force_multi 才放开到 max_messages。
            let max_total = if request.force_multi && multi_mode_for_task {
                max_messages_for_task
            } else {
                max_messages_for_task.min(3)
            };
            let mut reaction_slots = max_total.saturating_sub(primary_count).min(max_reactions);
            if reaction_slots == 0
                && attempts.len() > selected.len()
                && max_messages_for_task > primary_count
            {
                reaction_slots = 1;
            }
            // 导演点名的那个旁听者优先进入并发生成，避免它排在背景里被挤掉。
            if let Some(index) = attempts.iter().position(|plan| plan.reaction_required)
                && !selected.contains(&index)
                && selected.len() < primary_count + reaction_slots
            {
                selected.push(index);
            }
            for (index, _) in attempts.iter().enumerate() {
                if selected.len() >= primary_count + reaction_slots {
                    break;
                }
                if selected.contains(&index) {
                    continue;
                }
                selected.push(index);
            }

            if selected.len() >= 2 {
                parallel_enabled = true;
                // 玩家明确要求“你们几个各说一句”时，三个人都走完整回答，
                // 不再让后两位等主接话人开口；否则 6 秒等待 + 慢模型会把
                // 一轮三人齐答拖到十几秒。
                let collective_parallel =
                    collective_for_task && !force_all_attempts && !short_reaction;
                // 主接话人始终保留 low reasoning：同拍多个完整回答者时也不能
                // 把思考关掉，否则第一句正文会先到，但界面只有别人有“思考过程”，
                // 看起来像同一个角色被换成了另一个模型。首字延迟由并发预取抵消。
                // 非主接话的人在这一拍只做反应，避免同时生成几段完整回答。
                // 至少强制一个旁听者给反应：否则三行同时出现后两个人 pass，
                // 屏幕上又只剩一个人说话，看起来还是单人独白。
                let mut forced_reaction = selected
                    .iter()
                    .skip(primary_count)
                    .any(|&index| attempts[index].reaction_required);
                for &index in selected.iter().skip(primary_count) {
                    attempts[index].reaction_only = true;
                    if !forced_reaction {
                        attempts[index].reaction_required = true;
                        forced_reaction = true;
                    }
                    let required = attempts[index].reaction_required;
                    let note = if required {
                        "[同时发生] 这一拍几个人同时开口。你不是被点名的人，必须给一个即时反应：一句能接住话头的短话（60字以内），可以带一个具体动作；不要回答整段问题，不要总结，不能 pass。"
                    } else {
                        "[同时发生] 这一拍几个人同时开口。你不是被点名的人，有即时反应就给一个（一句60字以内、能接住话头的短话，或一个动作）；没有就 pass。不要回答整段问题，不要总结。"
                    };
                    let at = attempts[index].request.messages.len().saturating_sub(1);
                    attempts[index]
                        .request
                        .messages
                        .insert(at, InMessage::new("system", note));
                }
                for &index in selected.iter().take(primary_count) {
                    // 主接话人先开口；其他完整回答者要等前面的人落盘后，
                    // 带着“本轮已说”再生成，不能拿拍前快照盲答。
                    if attempts[index].id != baton_id_for_task {
                        continue;
                    }
                    let at = attempts[index].request.messages.len().saturating_sub(1);
                    attempts[index].request.messages.insert(
                        at,
                        InMessage::new(
                            "system",
                            "[同时发生] 这一拍你先开口。你只说自己这一句，不要等别人，也不要替别人收尾。",
                        ),
                    );
                }

                let (progress_tx, mut progress_rx) = tokio::sync::watch::channel(String::new());
                let mut jobs = Vec::new();
                let mut deferred = Vec::new();
                for &index in &selected {
                    let plan = &attempts[index];
                    let is_reaction = plan.reaction_only;
                    let is_baton = plan.id == baton_id_for_task;
                    // 集体提问不排队：三个人同时开口，各自拿一个不同落点。
                    // 普通提问仍保留“先听见主接话人开头再生成”的同拍互听。
                    if !is_reaction && !is_baton && !collective_parallel {
                        deferred.push(index);
                        continue;
                    }
                    let slot = selected
                        .iter()
                        .position(|&selected_index| selected_index == index)
                        .unwrap_or(0);
                    let mut context = if is_reaction {
                        format!(
                            "[同时发生] 这一拍几个人同时开口；主接话人是{}。你先给一个即时反应，不要等别人，也不要复述别人。",
                            baton_name_for_task
                        )
                    } else if collective_parallel {
                        let slot_note = match slot {
                            0 => "你先说。给出你个人最坚持的优先项，不要替别人总结。",
                            1 => {
                                "不要重复第一位最可能说的那个方向。换一个人、物、流程或证据的角度，给一个具体对象。"
                            }
                            _ => {
                                "不要做第三个重复答案。补一个条件、风险或具体做法，或者明确赞成/反对某一位。"
                            }
                        };
                        format!(
                            "[同拍齐答] 玩家要求你们几个人各自说一句。你们同时开口，彼此还没听见对方的具体内容。必须给一句正文，不能 pass，不能用动作代替回答。{}",
                            slot_note
                        )
                    } else {
                        "[同时发生] 这一拍你先开口；主接话人是你。你只说自己这一句，不要等别人，也不要替别人收尾。".to_string()
                    };
                    if is_reaction {
                        context.push_str(
                            "\n[你的位置] 你不是被点名的人。给一句 60 字以内、能接住话头的短话（可以带一个动作），或对旁人低声一句；不要回答整段问题。",
                        );
                    }
                    send_event(
                        &tx,
                        StreamEvent::ActorStart {
                            speaker_id: plan.id.clone(),
                            speaker_name: plan.name.clone(),
                            index,
                        },
                    )
                    .await;
                    prefetched_started.insert(plan.id.clone());
                    parallel_ids.insert(plan.id.clone());
                    jobs.push((index, context));
                }

                for (index, context) in jobs {
                    let mut plan = attempts[index].clone();
                    if plan.id == baton_id_for_task {
                        plan.progress = Some(progress_tx.clone());
                    }
                    let id = plan.id.clone();
                    let reaction_only = plan.reaction_only;
                    let engine_task = engine.clone();
                    let model_task = model.clone();
                    let rules_task = rules_for_tasks.clone();
                    let names_task = actor_names.clone();
                    let chat_task = chat_id_for_task.clone();
                    let tx_task = tx.clone();
                    pending.push(
                        async move {
                            let outcome = if reaction_only {
                                match tokio::time::timeout(
                                    Duration::from_secs(REACTION_TIMEOUT_SECS),
                                    run_actor_plan(
                                        &engine_task,
                                        model_task,
                                        &rules_task,
                                        &names_task,
                                        &chat_task,
                                        plan,
                                        Some(context),
                                        None,
                                        &tx_task,
                                    ),
                                )
                                .await
                                {
                                    Ok(outcome) => outcome,
                                    Err(_) => ActorOutcome::Passed,
                                }
                            } else {
                                run_actor_plan(
                                    &engine_task,
                                    model_task,
                                    &rules_task,
                                    &names_task,
                                    &chat_task,
                                    plan,
                                    Some(context),
                                    None,
                                    &tx_task,
                                )
                                .await
                            };
                            (id, outcome)
                        }
                        .boxed(),
                    );
                }

                // 主接话人如果已经结束且没留下正文，通道要能关闭；
                // 否则等待方会误以为它还在组织语言。
                drop(progress_tx);

                if !deferred.is_empty() {
                    // 等主接话人第一段正文；如果它一直不开口，6 秒后
                    // 让后面的人先接，形成“抢话”，而不是整拍空等。
                    let deadline = tokio::time::Instant::now() + Duration::from_millis(6_000);
                    let heard;
                    let mut baton_closed = false;
                    loop {
                        let current = progress_rx.borrow().clone();
                        if current.chars().count() >= 8 {
                            heard = current;
                            break;
                        }
                        let remaining =
                            deadline.saturating_duration_since(tokio::time::Instant::now());
                        if remaining.is_zero() {
                            heard = current;
                            break;
                        }
                        match tokio::time::timeout(remaining, progress_rx.changed()).await {
                            Ok(Ok(())) => continue,
                            Ok(Err(_)) => {
                                baton_closed = true;
                                heard = progress_rx.borrow().clone();
                                break;
                            }
                            Err(_) => {
                                heard = progress_rx.borrow().clone();
                                break;
                            }
                        }
                    }
                    let heard_context = if !heard.trim().is_empty() {
                        let clipped: String = heard.chars().take(160).collect();
                        format!(
                            "[同拍已开口] 主接话人{}刚说到：「{}」（可能还没说完）。你听见了这一段，可以接话、插话或改口；只写你此刻的一句，不要复述，也不要替 TA 说完。",
                            baton_name_for_task, clipped
                        )
                    } else if baton_closed {
                        format!(
                            "[同拍已开口] 主接话人{}这一拍没有先开口。你可以接话；你还没听见 TA 的具体内容，不要引用或猜测 TA 说了什么，只回应玩家或你看见的动作。",
                            baton_name_for_task
                        )
                    } else {
                        format!(
                            "[同拍已开口] 主接话人{}还在组织语言，尚未说出一句。你可以先接或抢话；你还没听见 TA 的具体内容，不要引用或猜测 TA 说了什么，只回应玩家或你看见的动作。",
                            baton_name_for_task
                        )
                    };
                    for index in deferred {
                        let plan = attempts[index].clone();
                        let id = plan.id.clone();
                        send_event(
                            &tx,
                            StreamEvent::ActorStart {
                                speaker_id: plan.id.clone(),
                                speaker_name: plan.name.clone(),
                                index,
                            },
                        )
                        .await;
                        prefetched_started.insert(plan.id.clone());
                        parallel_ids.insert(plan.id.clone());
                        let context = heard_context.clone();
                        let interrupt_rx = progress_rx.clone();
                        let engine_task = engine.clone();
                        let model_task = model.clone();
                        let rules_task = rules_for_tasks.clone();
                        let names_task = actor_names.clone();
                        let chat_task = chat_id_for_task.clone();
                        let tx_task = tx.clone();
                        pending.push(
                            async move {
                                let outcome = run_actor_plan(
                                    &engine_task,
                                    model_task,
                                    &rules_task,
                                    &names_task,
                                    &chat_task,
                                    plan,
                                    Some(context),
                                    Some(interrupt_rx),
                                    &tx_task,
                                )
                                .await;
                                (id, outcome)
                            }
                            .boxed(),
                        );
                    }
                }
            }
        }

        let mut said: Vec<SaidLine> = Vec::new();
        let mut spoke_ids: Vec<String> = Vec::new();
        let mut passed: Vec<(String, String)> = Vec::new();
        let mut spoke = 0usize;
        let mut full_spoke = 0usize;
        let mut failed = 0usize;
        let mut baton_spoke = false;
        let mut reaction_lines = 0usize;
        let mut mind_jobs: Vec<MindJob> = Vec::new();

        for (index, plan) in attempts.into_iter().enumerate() {
            if tx.is_closed() {
                return;
            }
            if parallel_enabled && !parallel_ids.contains(&plan.id) && plan.reaction_only {
                // 并发生成已经覆盖了这一拍的重点人物；背景旁听者不再逐个调模型，
                // 只补一条 pass，保持前端 floor log 完整。完整回答者不在这里
                // 跳过：他们要在主接话人之后顺序生成，才能听见上一句。
                passed.push((plan.id.clone(), plan.name.clone()));
                send_event(
                    &tx,
                    StreamEvent::ActorPass {
                        speaker_id: plan.id.clone(),
                        speaker_name: plan.name.clone(),
                    },
                )
                .await;
                continue;
            }
            if !force_all_attempts
                && full_spoke >= full_limit
                && reaction_lines >= reaction_limit
                && !prefetched.contains_key(&plan.id)
            {
                // 该说的完整回答够了，该给的反应也给完了；剩下不再调用模型，
                // 但仍发 pass，保证 floor log 完整。
                passed.push((plan.id.clone(), plan.name.clone()));
                send_event(
                    &tx,
                    StreamEvent::ActorPass {
                        speaker_id: plan.id.clone(),
                        speaker_name: plan.name.clone(),
                    },
                )
                .await;
                continue;
            }
            let is_baton = plan.id == baton_id_for_task;
            let is_reaction_only = plan.reaction_only && !force_all_attempts;
            let reaction_required = plan.reaction_required;
            let round_context = if is_baton {
                None
            } else if said.is_empty() {
                Some(fallback_context(&baton_name_for_task))
            } else {
                Some(scene_round_context(
                    &said,
                    &baton_name_for_task,
                    baton_spoke,
                    &plan.id,
                ))
            };
            let round_context = round_context.map(|mut context| {
                if is_reaction_only {
                    context.push_str(
                        "\n[你的位置] 你不是被点名的人。给一句 60 字以内、能接住话头的短话（可以带一个动作），或对旁人低声一句；不要回答整段问题。",
                    );
                }
                context
            });
            if !prefetched_started.contains(&plan.id) {
                send_event(
                    &tx,
                    StreamEvent::ActorStart {
                        speaker_id: plan.id.clone(),
                        speaker_name: plan.name.clone(),
                        index,
                    },
                )
                .await;
            }
            let plan_id = plan.id.clone();
            let plan_name = plan.name.clone();
            let outcome = if let Some(outcome) = prefetched.remove(&plan.id) {
                outcome
            } else if prefetched_started.contains(&plan.id) {
                // 只等轮到自己的那一份；别的演员先完成就先放进 map，
                // 等轮到他们时直接落盘，不再按最慢的人统一排队。
                let mut found = None;
                while found.is_none() {
                    match pending.next().await {
                        Some((id, outcome)) => {
                            if id == plan.id {
                                found = Some(outcome);
                            } else {
                                prefetched.insert(id, outcome);
                            }
                        }
                        None => break,
                    }
                }
                found.unwrap_or_else(|| ActorOutcome::Failed("演员并发任务提前结束".into()))
            } else if is_reaction_only {
                // 旁听反应只跑同一拍预取里已经排上的那一批；轮到它时
                // 预取没排上，说明它只是背景角色，直接 pass。不能再串行
                // 补一个五秒调用，否则主回答已经结束后还会多等一段。
                ActorOutcome::Passed
            } else {
                run_actor_plan(
                    &engine,
                    model.clone(),
                    &rules_for_tasks,
                    &actor_names,
                    &chat_id_for_task,
                    plan,
                    round_context,
                    None,
                    &tx,
                )
                .await
            };
            match outcome {
                ActorOutcome::Draft(draft) => {
                    let mut draft = *draft;
                    if is_reaction_only
                        && !reaction_only_allows(
                            draft.turn_type,
                            &draft.text,
                            draft.aside_to.is_some(),
                            reaction_required,
                        )
                    {
                        eprintln!(
                            "[reaction-reject] {} {:?} len={} text={}",
                            draft.name,
                            draft.turn_type,
                            draft.text.chars().count(),
                            draft.text
                        );
                        // 非被点名者不能借“反应”写一段完整回答。
                        passed.push((draft.id.clone(), draft.name.clone()));
                        send_event(
                            &tx,
                            StreamEvent::ActorPass {
                                speaker_id: draft.id,
                                speaker_name: draft.name,
                            },
                        )
                        .await;
                        continue;
                    }
                    if is_reaction_only && draft.turn_type == TurnType::Full {
                        // 很短的“不知道 / 别看我”可以留，但视觉上按反应处理。
                        draft.turn_type = TurnType::Reaction;
                    }
                    // 同拍里后一个演员偶尔会把前一个演员的整段话照抄一遍；
                    // 这种重复对群聊没有信息量，直接记为 pass。
                    if said
                        .iter()
                        .any(|line| text_too_similar(&line.text, &draft.text))
                    {
                        passed.push((draft.id.clone(), draft.name.clone()));
                        send_event(
                            &tx,
                            StreamEvent::ActorPass {
                                speaker_id: draft.id,
                                speaker_name: draft.name,
                            },
                        )
                        .await;
                        continue;
                    }
                    // 第一条尽快出；后面的给一点“正在输入”的节奏。
                    let delay_ms = if spoke == 0 {
                        draft.delay_ms.min(250)
                    } else {
                        draft.delay_ms.min(1000)
                    };
                    if delay_ms > 0 {
                        sleep(Duration::from_millis(delay_ms)).await;
                    }
                    let speaker_id = draft.id.clone();
                    let speaker_name = draft.name.clone();
                    let text = draft.text.clone();
                    let requested_aside = draft.aside_to.clone().or_else(|| {
                        stage_aside_for_task
                            .as_ref()
                            .filter(|stage| stage.speaker.as_deref() == Some(draft.name.as_str()))
                            .map(|stage| stage.target.clone())
                    });
                    let earshot = requested_aside.as_deref().and_then(|target| {
                        aside_earshot(&draft.id, target, &actor_ids_for_task, &user_name_for_task)
                    });
                    // 目标不在场/无法解析时，不要留下一条“看起来是低声、
                    // 实际全场都听得见”的消息。
                    let aside_to = if earshot.is_some() {
                        requested_aside
                    } else {
                        None
                    };
                    // 玩家名字可能是默认的 User；界面标签应说“低声给你”/“回你”，
                    // 而不是把内部用户名暴露出来。
                    let display_target = |target: &str| {
                        if target == user_name_for_task {
                            "你".to_string()
                        } else {
                            target.to_string()
                        }
                    };
                    let aside_display = aside_to.as_deref().map(display_target);
                    let reply_display = draft.reply_to.as_deref().map(display_target);
                    let thread_id = thread_id_for_reply(
                        turn_index_for_task,
                        &base_thread_id_for_task,
                        &draft.id,
                        aside_to.as_deref(),
                        &actor_ids_for_task,
                    );
                    match commit_actor_reply(
                        &engine,
                        &group_id_for_task,
                        &chat_id_for_task,
                        &draft.id,
                        &draft.name,
                        private_for_task.as_deref(),
                        &draft.timed_world_info,
                        &text,
                        draft.beat_contract.as_ref(),
                        draft.reasoning,
                        reply_display.clone(),
                        aside_display.as_deref(),
                        earshot.as_deref(),
                        draft.turn_type,
                        Some(&thread_id),
                        &present_ids_for_task,
                        draft.move_to.as_deref(),
                        false,
                        true,
                    )
                    .await
                    {
                        Ok(chat) => {
                            message_count = chat.messages.len();
                            spoke += 1;
                            mind_jobs.push(mind_job_for_reply(
                                &state_for_task,
                                &speaker_id,
                                &speaker_name,
                                &text,
                            ));
                            if is_baton {
                                baton_spoke = true;
                            }
                            if matches!(draft.turn_type, TurnType::Reaction | TurnType::Nonverbal) {
                                reaction_lines += 1;
                            } else {
                                full_spoke += 1;
                            }
                            spoke_ids.push(speaker_id.clone());
                            said.push(SaidLine {
                                speaker_id: speaker_id.clone(),
                                name: speaker_name.clone(),
                                text: text.clone(),
                                reply_to: reply_display.clone(),
                                aside_to: aside_display.clone(),
                                turn_type: draft.turn_type,
                                thread_id: Some(thread_id.clone()),
                                earshot: earshot.clone(),
                            });
                            send_event(
                                &tx,
                                StreamEvent::ActorDone {
                                    speaker_id,
                                    speaker_name,
                                    text,
                                    message_count,
                                    reply_to: reply_display,
                                    aside_to: aside_display,
                                    turn_type: Some(draft.turn_type.as_str().to_string()),
                                    thread_id: Some(thread_id),
                                },
                            )
                            .await;
                        }
                        Err(err) => {
                            failed += 1;
                            tracing::warn!(error = %err, "自由接话：演员消息落盘失败");
                            send_event(
                                &tx,
                                StreamEvent::ActorError {
                                    speaker_id,
                                    speaker_name,
                                    message: err.to_string(),
                                },
                            )
                            .await;
                        }
                    }
                }
                ActorOutcome::Passed => {
                    passed.push((plan_id.clone(), plan_name.clone()));
                    send_event(
                        &tx,
                        StreamEvent::ActorPass {
                            speaker_id: plan_id,
                            speaker_name: plan_name,
                        },
                    )
                    .await;
                }
                ActorOutcome::Failed(err) => {
                    failed += 1;
                    tracing::warn!(error = %err, "自由接话：演员调用失败");
                    send_event(
                        &tx,
                        StreamEvent::ActorError {
                            speaker_id: plan_id,
                            speaker_name: plan_name,
                            message: err,
                        },
                    )
                    .await;
                }
            }
        }

        // 侧对话线程：最后一句如果是角色对另一个角色低声，就允许这条
        // 线程继续到最多四句，形成 A→B→A→B。只续同一对角色，
        // 且强制继续低声，避免私聊内容漏进公开舞台。
        if !force_all_attempts && !is_private_scene {
            let mut extra_calls = 0usize;
            while extra_calls < MAX_THREAD_TURNS.saturating_sub(1) && !tx.is_closed() {
                let Some(thread) = active_private_thread(&said, &actor_ids_for_task) else {
                    break;
                };
                let Some(plan) = thread_plan_pool_for_task
                    .iter()
                    .find(|plan| plan.id == thread.next_id)
                    .cloned()
                else {
                    break;
                };
                let estimate = plan.prompt_tokens as u64
                    + plan
                        .request
                        .max_tokens
                        .unwrap_or(REACTION_MAX_TOKENS)
                        .min(ACTOR_MAX_TOKENS) as u64;
                let Ok(extra_quota) = reserve_token_quota_for(&state_for_task, estimate).await
                else {
                    break;
                };
                let context = side_thread_context(&thread, &said, &plan.id);
                send_event(
                    &tx,
                    StreamEvent::ActorStart {
                        speaker_id: thread.next_id.clone(),
                        speaker_name: plan.name.clone(),
                        index: spoke + extra_calls,
                    },
                )
                .await;
                let outcome = run_actor_plan(
                    &engine,
                    model.clone(),
                    &rules_for_tasks,
                    &actor_names,
                    &chat_id_for_task,
                    plan,
                    Some(context),
                    None,
                    &tx,
                )
                .await;
                extra_quota.settle().await;
                let ActorOutcome::Draft(draft) = outcome else {
                    break;
                };
                let ActorDraft {
                    id,
                    name,
                    text,
                    reasoning,
                    turn_type,
                    timed_world_info,
                    ..
                } = *draft;
                if text.trim().is_empty()
                    || said.iter().any(|line| text_too_similar(&line.text, &text))
                {
                    break;
                }
                let earshot = vec![thread.next_id.clone(), thread.other_id.clone()];
                let target = thread.other_name.clone();
                match commit_actor_reply(
                    &engine,
                    &group_id_for_task,
                    &chat_id_for_task,
                    &id,
                    &name,
                    None,
                    &timed_world_info,
                    &text,
                    None,
                    reasoning,
                    Some(target.clone()),
                    Some(target.as_str()),
                    Some(earshot.as_slice()),
                    turn_type,
                    Some(thread.id.as_str()),
                    &present_ids_for_task,
                    None,
                    false,
                    true,
                )
                .await
                {
                    Ok(chat) => {
                        message_count = chat.messages.len();
                        spoke += 1;
                        mind_jobs.push(mind_job_for_reply(&state_for_task, &id, &name, &text));
                        spoke_ids.push(id.clone());
                        said.push(SaidLine {
                            speaker_id: id.clone(),
                            name: name.clone(),
                            text: text.clone(),
                            reply_to: Some(target.clone()),
                            aside_to: Some(target.clone()),
                            turn_type,
                            thread_id: Some(thread.id.clone()),
                            earshot: Some(earshot),
                        });
                        send_event(
                            &tx,
                            StreamEvent::ActorDone {
                                speaker_id: id,
                                speaker_name: name,
                                text,
                                message_count,
                                reply_to: Some(target.clone()),
                                aside_to: Some(target),
                                turn_type: Some(turn_type.as_str().to_string()),
                                thread_id: Some(thread.id),
                            },
                        )
                        .await;
                        extra_calls += 1;
                    }
                    Err(err) => {
                        tracing::warn!(error = %err, "侧对话线程：续写落盘失败");
                        break;
                    }
                }
            }
        }

        // 焦点簇以外的在场者属于背景簇：没有收到这条广播，也不产生模型调用。
        // 只记进 floor log，供调试和后续策略使用；不向前端发一串 pass 动画。
        for (name, id) in actor_ids_for_task.iter() {
            if focus_ids_for_task.iter().any(|focus_id| focus_id == id) {
                continue;
            }
            if !passed.iter().any(|(known_id, _)| known_id == id) {
                passed.push((id.clone(), name.clone()));
            }
        }

        // pass 是模型学“可以让话”的唯一反例。悄悄话不记，避免把私密在场
        // 信息写进公共 header；调用失败也不记成 pass。
        if !is_private_scene {
            let spoke_names: Vec<String> = said.iter().map(|line| line.name.clone()).collect();
            let passed_names: Vec<String> = passed.iter().map(|(_, name)| name.clone()).collect();
            if !spoke_names.is_empty() || !passed_names.is_empty() {
                match engine
                    .store
                    .load_group_chat(&group_id_for_task, &chat_id_for_task)
                {
                    Ok(mut latest) => {
                        let turn = latest
                            .messages
                            .iter()
                            .filter(|message| message.is_user)
                            .count();
                        latest.record_floor_event(
                            FloorEvent {
                                turn,
                                baton: baton_name_for_task.clone(),
                                spoke: spoke_names,
                                passed: passed_names,
                            },
                            64,
                        );
                        if let Err(err) = engine.store.save_group_chat(
                            &group_id_for_task,
                            &chat_id_for_task,
                            &latest,
                        ) {
                            tracing::warn!(error = %err, "自由接话：发言记录落盘失败");
                        }
                    }
                    Err(err) => {
                        tracing::warn!(error = %err, "自由接话：读取聊天以记录发言失败");
                    }
                }
            }
        }

        // 演员都结束后再启动导演：导演是下一拍的舞台注，不该和主回答
        // 抢同一个模型网关。它仍然只读拍前快照，后续由后台任务合并。
        let director_task = if !is_private_scene && state_for_task.director_enabled {
            let mut director_chat = director_snapshot;
            let director_state = state_for_task.clone();
            let director_chat_id = chat_id_for_task.clone();
            let director_turn = turn_index_for_task as u32;
            Some(tokio::spawn(async move {
                let result = tokio::time::timeout(
                    Duration::from_secs(45),
                    director::run(
                        &director_state,
                        &director_group_for_task,
                        &mut director_chat,
                        &director_chat_id,
                        &director_input_for_task,
                        director_turn,
                    ),
                )
                .await;
                (director_chat, result)
            }))
        } else {
            None
        };

        if let Some(handle) = director_task {
            let merge_state = state_for_task.clone();
            let merge_group = group_id_for_task.clone();
            let merge_chat = chat_id_for_task.clone();
            let merge_turn = turn_index_for_task;
            let merge_present = present_names_for_tick.clone();
            tokio::spawn(async move {
                let (director_chat, result) = match handle.await {
                    Ok(value) => value,
                    Err(err) => {
                        tracing::warn!(error = %err, "自由接话：导演任务失败");
                        return;
                    }
                };
                let turn = match result {
                    Ok(turn) => turn,
                    Err(_) => {
                        tracing::warn!("自由接话：导演超时，跳过本轮后置");
                        return;
                    }
                };
                // 不和新一拍抢锁：导演结果只对产生它的那一拍有效，
                // 等不到空档就直接放弃，避免把新状态覆盖回旧值。
                let mut lease = None;
                for _ in 0..150 {
                    match merge_state.engine.store.try_lock_generation(
                        "group",
                        &merge_group,
                        &merge_chat,
                    ) {
                        Ok(Some(value)) => {
                            lease = Some(value);
                            break;
                        }
                        Ok(None) => {
                            tokio::time::sleep(Duration::from_millis(200)).await;
                        }
                        Err(err) => {
                            tracing::warn!(error = %err, "自由接话：导演状态合并取锁失败");
                            return;
                        }
                    }
                }
                let Some(_lease) = lease else {
                    tracing::warn!("自由接话：导演状态合并等待超时，跳过");
                    return;
                };
                let mut latest = match merge_state
                    .engine
                    .store
                    .load_group_chat(&merge_group, &merge_chat)
                {
                    Ok(chat) => chat,
                    Err(err) => {
                        tracing::warn!(error = %err, "自由接话：读取聊天以合并导演状态失败");
                        return;
                    }
                };
                let latest_turn = latest
                    .messages
                    .iter()
                    .filter(|message| message.is_user)
                    .count();
                if latest_turn != merge_turn {
                    tracing::debug!(
                        expected = merge_turn,
                        actual = latest_turn,
                        "自由接话：导演结果已过期，丢弃"
                    );
                    return;
                }
                // 导演跑在拍前快照上；只把它的世界状态和下一拍舞台注
                // 合并回来，演员刚写进去的台词不会被旧快照覆盖。
                director::copy_state_from(&mut latest, &director_chat);
                // 导演没覆盖到的离场角色，按回合结算他们上一拍写下的
                // “下一步”。世界不能只停留在一条静态计划上。
                director::advance_offscreen(&mut latest, &merge_present, merge_turn as u32);
                director::set_pending_note(&mut latest, turn.note);
                if let Err(err) =
                    merge_state
                        .engine
                        .store
                        .save_group_chat(&merge_group, &merge_chat, &latest)
                {
                    tracing::warn!(error = %err, "自由接话：导演状态落盘失败");
                }
            });
        }

        // 旁白和演员并行生成；演员落盘后把旁白插回这一轮用户消息
        // 前面，保持“旁白 → 玩家 → 角色”的阅读顺序。
        if let Some(handle) = narrator_task {
            match handle.await {
                Ok(Some((text, camera))) => {
                    if let Ok(mut latest) = engine
                        .store
                        .load_group_chat(&group_id_for_task, &chat_id_for_task)
                    {
                        let insert_at = if latest
                            .messages
                            .get(user_message_index)
                            .is_some_and(|message| message.is_user)
                        {
                            user_message_index
                        } else {
                            latest
                                .messages
                                .iter()
                                .rposition(|message| message.is_user)
                                .unwrap_or(latest.messages.len())
                        };
                        let mut message = ChatMessage::assistant("旁白", &text);
                        let mut extra = json!({
                            "narrator": true,
                            "scene": narrator_scene_key,
                            "perspective": perspective.as_str(),
                            "dimworld_scene_location": latest
                                .scene_state()
                                .map(|state| state.location.trim().to_string())
                                .unwrap_or_default(),
                        });
                        if let Some(camera) = &camera
                            && !camera.is_empty()
                        {
                            extra["dimworld_camera"] =
                                serde_json::to_value(camera).unwrap_or(Value::Null);
                        }
                        message.extra = extra;
                        dimworld_core::story_time::stamp_next(
                            &latest.messages[..insert_at],
                            &mut message,
                        );
                        latest.messages.insert(insert_at, message);
                        if let Err(err) = engine.store.save_group_chat(
                            &group_id_for_task,
                            &chat_id_for_task,
                            &latest,
                        ) {
                            tracing::warn!(error = %err, "自由接话：旁白落盘失败");
                        } else {
                            message_count = latest.messages.len();
                        }
                    }
                }
                Ok(None) => {}
                Err(err) => {
                    tracing::warn!(error = %err, "自由接话：旁白任务失败");
                }
            }
        }

        // 旁白已经插回用户消息前面；现在放开租约，让场景记忆和
        // 后台导演合并能写回。所有离场地点各走一拍，按地点顺序串行落盘，
        // 避免多个分线同时写同一个 chat 文件互相覆盖。
        let offscreen_targets = if is_private_scene {
            Vec::new()
        } else {
            state_for_task
                .engine
                .store
                .load_group_chat(&group_id_for_task, &chat_id_for_task)
                .map(|chat| choose_offscreen_targets(&chat, &offscreen_group_for_task))
                .unwrap_or_default()
        };
        tracing::info!(
            count = offscreen_targets.len(),
            locations = ?offscreen_targets
                .iter()
                .map(|target| target.location.as_str())
                .collect::<Vec<_>>(),
            "分线：本拍离场地点"
        );
        // 并发只跑模型和提示词构建；两个地点同时开工，谁先完成都先拿着
        // 自己的草稿等落盘。落盘在下面按地点顺序串行执行，因为多个分线
        // 写的是同一个 chat 文件，必须避免丢更新。
        // 分线分隔条每拍只发一次：三个地点同时开工时若各自发一条，
        // 前端会连出三条“另一条线”，读者会误以为剧情跳了三次。
        if !offscreen_targets.is_empty() {
            let locations = offscreen_targets
                .iter()
                .map(|target| target.location.as_str())
                .collect::<Vec<_>>()
                .join(" / ");
            send_event(
                &tx,
                StreamEvent::SceneSideStart {
                    location: locations,
                },
            )
            .await;
        }
        let generation_started = Instant::now();
        let mut generations = Vec::with_capacity(offscreen_targets.len());
        for target in &offscreen_targets {
            generations.push(prepare_offscreen_tick(
                &state_for_task,
                &offscreen_group_for_task,
                &group_id_for_task,
                &chat_id_for_task,
                &rules_for_tasks,
                &tx,
                target.clone(),
            ));
        }
        let prepared = join_all(generations).await;
        tracing::info!(
            count = offscreen_targets.len(),
            elapsed_ms = generation_started.elapsed().as_millis() as u64,
            "分线：并发生成完成"
        );
        for (target, prepared) in offscreen_targets.into_iter().zip(prepared) {
            let location = target.location.clone();
            let actor_id = target.actor_id.clone();
            let Some(prepared) = prepared else {
                tracing::warn!(
                    location = location.as_str(),
                    actor = actor_id.as_str(),
                    "分线：未生成"
                );
                continue;
            };
            let mind_job = offscreen_mind_job(&state_for_task, &prepared);
            let commit_started = Instant::now();
            if let Some(chat) = commit_offscreen_reply(
                &state_for_task,
                &group_id_for_task,
                &chat_id_for_task,
                prepared,
            )
            .await
            {
                message_count = chat.messages.len();
                spoke += 1;
                mind_jobs.push(mind_job);
                tracing::info!(
                    location = location.as_str(),
                    actor = actor_id.as_str(),
                    elapsed_ms = commit_started.elapsed().as_millis() as u64,
                    "分线：已落盘"
                );
            } else {
                tracing::warn!(
                    location = location.as_str(),
                    actor = actor_id.as_str(),
                    "分线：落盘失败"
                );
            }
        }
        quota.settle().await;
        drop(_generation_lease);
        // 心智复盘不产生正文，也不影响下一拍能否开始；放到响应关闭后
        // 再跑。它自己重新抢同一把会话锁，拿不到就保留确定性旧卡。
        spawn_offscreen_mind_jobs(
            &state_for_task,
            &group_id_for_task,
            &chat_id_for_task,
            mind_jobs,
        );

        spawn_scene_memory(
            &state_for_task,
            &group_id_for_task,
            &chat_id_for_task,
            spoke_ids,
            is_private_scene,
        );

        send_event(
            &tx,
            StreamEvent::SceneDone {
                message_count,
                spoke,
                failed,
            },
        )
        .await;
        tracing::info!(
            group = group_id_for_task.as_str(),
            chat = chat_id_for_task.as_str(),
            elapsed_ms = started_at.elapsed().as_millis() as u64,
            spoke,
            failed,
            "群聊自由接话完成"
        );
        // 一整拍群聊的端到端耗时：包含每个演员的模型调用、串行落盘和收尾。
        // 有演员失败就记一次错误，方便和单聊 chat.generate 对比。
        dimworld_agent::metrics::observe("chat.ensemble", started_at.elapsed(), failed == 0);
    });

    Ok(Sse::new(ReceiverStream::new(rx)).keep_alive(KeepAlive::default()))
}
#[path = "ensemble/actor_attempts.rs"]
mod actor_attempts;
#[path = "ensemble/messages.rs"]
mod messages;
#[path = "ensemble/offscreen.rs"]
mod offscreen;
#[path = "ensemble/scene_rules.rs"]
mod scene_rules;

use actor_attempts::*;
use messages::*;
use offscreen::*;
use scene_rules::*;

#[derive(Debug, Clone, PartialEq, Eq)]
struct OffscreenTarget {
    location: String,
    actor_id: String,
    actor_name: String,
}

/// 并发阶段只生成、不落盘。落盘阶段按固定顺序串行写同一个 chat 文件，
/// 避免多个地点同时 `save_group_chat` 互相覆盖。
struct PreparedOffscreen {
    actor_id: String,
    actor_name: String,
    text: String,
    reasoning: String,
    timed_world_info: TimedWorldInfo,
    reply_to: Option<String>,
    turn_type: TurnType,
    present_ids: Vec<String>,
}

/// 分线心智复盘只带“这个角色自己的最后一句话”，模型调用可以并发；
/// 结果最后由主流程合并进同一份 chat，避免多个 header 写回互相覆盖。
#[derive(Debug, Clone)]
struct MindJob {
    actor_id: String,
    actor_name: String,
    text: String,
    model: String,
    goal: Option<String>,
}

/// 演员的 `move_to` 只该是地点名，不该带“检查阀门”“找福斯”“守着”这类动作。
/// 模型经常把“我到了锅炉房检查阀门”整句塞进来；不清理会让同一个地点在
/// `actor_locations` 里裂成“锅炉房”和“锅炉房检查阀门”两个场景。
pub(crate) fn sanitize_move_to(raw: &str) -> String {
    let mut text = raw
        .trim()
        .trim_matches(|ch: char| {
            ch.is_whitespace()
                || matches!(
                    ch,
                    '“' | '”'
                        | '"'
                        | '\''
                        | '「'
                        | '」'
                        | '，'
                        | ','
                        | '。'
                        | '；'
                        | ';'
                        | '：'
                        | ':'
                )
        })
        .to_string();
    // 先掐掉地点后面的从句/补充说明。
    if let Some(pos) = text
        .char_indices()
        .find(|(_, ch)| {
            matches!(
                ch,
                '，' | ',' | '。' | '；' | ';' | '：' | ':' | '（' | '(' | '—' | '…'
            )
        })
        .map(|(pos, _)| pos)
    {
        text = text[..pos].trim().to_string();
    }
    // 再掐掉地点后的动作。只在动作词不位于开头时截断，
    // 避免把“检修口”这种本身带动词的地点名砍没。
    const ACTIONS: &[&str] = &[
        "检查", "查看", "巡查", "巡视", "搜查", "搜索", "寻找", "调查", "探查", "查", "找", "守着",
        "守", "盯着", "盯", "等着", "等", "看看",
    ];
    let mut cut = text.chars().count();
    for action in ACTIONS {
        if let Some(pos) = text.find(action) {
            let before = text[..pos].chars().count();
            if before >= 2 {
                cut = cut.min(text[..pos].trim_end().chars().count());
            }
        }
    }
    if cut < text.chars().count() {
        text = text.chars().take(cut).collect::<String>();
    }
    text.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::StreamExt;

    #[test]
    fn sanitize_move_to_keeps_place_name_only() {
        assert_eq!(sanitize_move_to("锅炉房检查阀门"), "锅炉房");
        assert_eq!(sanitize_move_to("塔顶夹层找福斯"), "塔顶夹层");
        assert_eq!(sanitize_move_to("大钟楼齿轮室，守着血迹"), "大钟楼齿轮室");
        assert_eq!(sanitize_move_to("检修口"), "检修口");
        assert_eq!(sanitize_move_to("锅炉房"), "锅炉房");
    }

    #[test]
    fn local_memory_notes_follow_the_current_location() {
        use dimworld_domain::SceneState;

        let mut chat = ChatFile {
            header: json!({ "chat_metadata": {} }),
            messages: Vec::new(),
            timing_len_hint: None,
        };
        let mut scene = SceneState {
            location: "锅炉房".into(),
            ..Default::default()
        };
        scene.set_location_summary("锅炉房", "柯拉发现阀杆裂纹。", 3);
        scene.set_location_summary("大钟楼齿轮室", "福斯发现插销从外头能推开。", 4);
        chat.set_scene_state(&scene);

        let notes = local_memory_notes(&chat);
        assert_eq!(notes.len(), 1);
        assert!(notes[0].contains("锅炉房"));
        assert!(notes[0].contains("柯拉发现阀杆裂纹"));
        assert!(!notes[0].contains("插销"));

        let mut scene = chat.scene_state().unwrap();
        scene.location = "大钟楼齿轮室".into();
        chat.set_scene_state(&scene);
        let notes = local_memory_notes(&chat);
        assert_eq!(notes.len(), 1);
        assert!(notes[0].contains("福斯发现插销从外头能推开"));
        assert!(!notes[0].contains("阀杆"));

        let mut scene = chat.scene_state().unwrap();
        scene.location = "塔顶夹层".into();
        chat.set_scene_state(&scene);
        assert!(local_memory_notes(&chat).is_empty());
    }

    #[test]
    fn split_scene_offscreen_target_rotates_between_locations() {
        use dimworld_domain::SceneState;

        let mut chat = ChatFile {
            header: json!({ "chat_metadata": {} }),
            messages: Vec::new(),
            timing_len_hint: None,
        };
        let mut scene = SceneState {
            location: "大钟楼齿轮室".into(),
            ..Default::default()
        };
        scene.pin_actor("aida", "锅炉房");
        scene.pin_actor("horn", "塔顶夹层");
        chat.set_scene_state(&scene);
        let group = Group {
            members: vec!["aida".into(), "horn".into(), "fuse".into()],
            ..Default::default()
        };
        let targets = choose_offscreen_targets(&chat, &group);
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[0].location, "塔顶夹层");
        assert_eq!(targets[0].actor_id, "horn");
        assert_eq!(targets[1].location, "锅炉房");
        assert_eq!(targets[1].actor_id, "aida");

        let first = choose_offscreen_target(&chat, &group).expect("应选出一条分线");
        assert_eq!(first.location, "塔顶夹层");
        assert_eq!(first.actor_id, "horn");

        let mut beat = ChatMessage::assistant("霍恩", "我把烟斗磕了磕。");
        beat.set_speaker_id("horn");
        scene::set_message_location(&mut beat, "塔顶夹层");
        if !beat.extra.is_object() {
            beat.extra = json!({});
        }
        beat.extra["dimworld_offscreen"] = Value::Bool(true);
        chat.messages.push(beat);
        let second = choose_offscreen_target(&chat, &group).expect("另一条分线仍应可选");
        assert_eq!(second.location, "锅炉房");
        assert_eq!(second.actor_id, "aida");
    }

    #[test]
    fn streamed_text_wins_when_saved_actor_text_is_a_truncated_prefix() {
        let full = "我把半瓶松节油搁在齿槽边，瓶口冲着艾达：“别看我，闻。”";
        let cut = "我把半瓶松节油搁在齿槽边，瓶口冲着艾达";
        assert_eq!(prefer_streamed_text(cut, full), full);
        assert_eq!(prefer_streamed_text("完整一句。", "完整"), "完整一句。");
        assert_eq!(prefer_streamed_text("半句", "另半句"), "半句");
    }

    #[test]
    fn perspective_defaults_to_first_person_and_round_trips() {
        let mut chat = ChatFile {
            header: json!({ "chat_metadata": {} }),
            messages: Vec::new(),
            timing_len_hint: None,
        };
        assert_eq!(
            perspective_from_header(&chat),
            ScenePerspective::FirstPerson
        );
        set_perspective_in_header(&mut chat, ScenePerspective::ThirdLimited);
        assert_eq!(
            perspective_from_header(&chat),
            ScenePerspective::ThirdLimited
        );
        assert_eq!(
            chat.header
                .pointer("/chat_metadata/dimworld_perspective")
                .and_then(Value::as_str),
            Some("third_limited")
        );
    }

    #[test]
    fn live_perspective_rejects_omniscient_and_downgrades_legacy_header() {
        assert_eq!(
            resolve_live_perspective(
                Some(ScenePerspective::ThirdOmniscient),
                ScenePerspective::FirstPerson
            ),
            Err(
                "实时场景不支持第三人称全知；请切到第一人称或第三人称有限。全知只用于回放/小说化。"
            )
        );
        assert_eq!(
            resolve_live_perspective(None, ScenePerspective::ThirdOmniscient),
            Ok(ScenePerspective::ThirdLimited)
        );
        assert_eq!(
            resolve_live_perspective(
                Some(ScenePerspective::ThirdLimited),
                ScenePerspective::FirstPerson
            ),
            Ok(ScenePerspective::ThirdLimited)
        );
        assert_eq!(
            resolve_live_perspective(None, ScenePerspective::FirstPerson),
            Ok(ScenePerspective::FirstPerson)
        );
    }

    #[test]
    fn group_scene_request_accepts_optional_perspective() {
        let request: GroupSceneRequest = serde_json::from_value(json!({
            "user_input": "我推门进去。",
            "perspective": "third_omniscient"
        }))
        .expect("场景请求应接受视角字段");
        assert_eq!(request.perspective, Some(ScenePerspective::ThirdOmniscient));
    }

    #[test]
    fn parse_actor_decision_accepts_fenced_json() {
        let decision = parse_actor_decision(
            "```json\n{\"speak\":true,\"text\":\"你等等。\",\"delay_ms\":420,\"to\":\"巴伦\",\"aside\":true}\n```",
        );
        assert!(decision.speak);
        assert_eq!(decision.text, "你等等。");
        assert_eq!(decision.delay_ms, 420);
        assert_eq!(decision.reply_to.as_deref(), Some("巴伦"));
        assert!(decision.aside);
    }

    #[test]
    fn parse_actor_decision_honors_pass() {
        let decision = parse_actor_decision("{\"speak\":false}");
        assert!(!decision.speak);
        let decision = parse_actor_decision("[pass]");
        assert!(!decision.speak);
    }

    #[test]
    fn parse_actor_decision_keeps_first_complete_object() {
        let decision =
            parse_actor_decision("{\"speak\":true,\"text\":\"我退半步。\"}\n{\"speak\":false}");
        assert!(decision.speak);
        assert_eq!(decision.text, "我退半步。");
    }

    #[test]
    fn parse_actor_decision_falls_back_to_plain_text() {
        let decision = parse_actor_decision("都快晌午了。");
        assert!(decision.speak);
        assert_eq!(decision.text, "都快晌午了。");
    }

    #[test]
    fn actor_stream_text_reads_partial_json() {
        let raw = "```json\n{\"speak\":true,\"text\":\"地下迷宫";
        assert_eq!(actor_stream_text(raw).as_deref(), Some("地下迷宫"));
        let raw = "{\"speak\":true,\"text\":\"他说：\\\"别动。\\\"\"}";
        assert_eq!(actor_stream_text(raw).as_deref(), Some("他说：\"别动。\""));
        let raw = "{\"speak\":true,\"text\":\"第一行\\n第二行\"}";
        assert_eq!(actor_stream_text(raw).as_deref(), Some("第一行\n第二行"));
    }

    #[test]
    fn actor_stream_text_waits_for_complete_escape() {
        assert_eq!(
            actor_stream_text("{\"text\":\"半截\\").as_deref(),
            Some("半截")
        );
        assert_eq!(
            actor_stream_text("{\"text\":\"半截\\u4e2").as_deref(),
            Some("半截")
        );
        assert_eq!(
            actor_stream_text("{\"text\":\"半截\\u4e2d\"}").as_deref(),
            Some("半截中")
        );
        assert_eq!(actor_stream_text("{\"speak\":false}"), None);
    }

    #[test]
    fn parse_actor_decision_recovers_truncated_json() {
        let decision = parse_actor_decision(
            "{\"speak\":true,\"text\":\"我按紧剑柄。我最在意戒律堂别往我身后看。活下来，丹药我给你双份；丹和",
        );
        assert!(decision.speak);
        assert_eq!(
            decision.text,
            "我按紧剑柄。我最在意戒律堂别往我身后看。活下来，丹药我给你双份；丹和"
        );
        assert!(!decision.text.contains("\"speak\""));
    }

    #[test]
    fn ensemble_note_keeps_stage_before_rules() {
        let note = ensemble_author_note(
            Some("[暗场] 当前时间：晌午。"),
            false,
            false,
            ScenePerspective::FirstPerson,
        );
        assert!(note.starts_with("[当前舞台]"));
        assert!(note.contains("晌午"));
        assert!(note.contains("群聊接话规则"));
        assert!(note.contains("主接话人"));
        assert!(note.contains("第一人称在场"));
        assert!(!note.contains("[多人接话模式]"));
    }

    #[test]
    fn ensemble_note_allows_multi_speaker_when_requested() {
        let note = ensemble_author_note(None, false, true, ScenePerspective::ThirdLimited);
        assert!(note.contains("[多人接话模式]"));
        assert!(note.contains("不是每个人都必须说"));
        assert!(note.contains("只有明确补充、反对或追问才开口"));
        assert!(note.contains("第三人称有限"));
        assert!(!note.contains("不要因为主接话人已经开口就默认 pass"));
    }

    #[test]
    fn baton_note_only_gives_the_floor_to_one_actor() {
        let note = ensemble_author_note(None, false, false, ScenePerspective::FirstPerson);
        assert!(
            actor_baton_note(&note, true, "米拉", false, true, false, false)
                .contains("主接话人是你")
        );
        assert!(
            actor_baton_note(&note, true, "米拉", false, false, false, false)
                .contains("也可以 pass")
        );
        assert!(
            actor_baton_note(&note, false, "米拉", false, true, false, false)
                .contains("你默认 pass")
        );
        assert!(
            actor_baton_note(&note, false, "米拉", true, true, false, false)
                .contains("允许少量插话")
        );
        let reaction = actor_baton_note(&note, false, "米拉", false, true, true, true);
        assert!(reaction.contains("本轮你只做反应"));
        assert!(reaction.contains("不能 pass"));
        assert!(reaction.contains("不要回答玩家的问题"));
        assert!(reaction_only_allows(
            TurnType::Reaction,
            "嗯。",
            false,
            false
        ));
        assert!(reaction_only_allows(
            TurnType::Full,
            "不知道。",
            false,
            false
        ));
        assert!(reaction_only_allows(
            TurnType::Full,
            "（按剑不动）灯铃都没响清，师叔就别拿含混话当证了。",
            false,
            false
        ));
        // 一个动作加半句话，长度 36 左右，是现场旁听能接受的即时反应，
        // 不该因为旧 28 字上限在落盘时被删掉。
        assert!(reaction_only_allows(
            TurnType::Full,
            "我摸了下腰间铜哨，又矮身退了半步——这火可别赖我头上，炉子不是我添的柴。",
            false,
            false
        ));
        assert!(!reaction_only_allows(
            TurnType::Full,
            "我觉得这件事要从长计议，先看看柴够不够，再决定今晚怎么安排，另外还得问问其他人有没有别的想法，免得临时出岔子。",
            false,
            false
        ));
        assert!(!reaction_only_allows(
            TurnType::Reaction,
            "这句话虽然标了短反应，但实际上已经远远超过四十四个字，不能再算即时反应，否则旁听者会借机写出一整段完整回答，把多人对话又变成轮流发言。",
            false,
            false
        ));
        // 导演点名要反应时，一个 30 字的动作应该能过，而不是被 12 字上限误杀。
        assert!(reaction_only_allows(
            TurnType::Full,
            "（用剑鞘拨开丹炉那边飘来的毒烟，退半步）",
            false,
            true
        ));
    }

    #[test]
    fn ensemble_rules_cover_prop_boundary_and_default_pass() {
        assert!(ENSEMBLE_RULES.contains("不要拿别人的"));
        assert!(ENSEMBLE_RULES.contains("默认 pass"));
        assert!(ENSEMBLE_RULES.contains("短反应"));
        assert!(ENSEMBLE_RULES.contains("[本轮已说]"));
        assert!(ENSEMBLE_RULES.contains("不要借用其他角色的自称"));
        assert!(ENSEMBLE_RULES.contains("不要每拍都用同一个身体动作开场"));
    }

    #[test]
    fn duplicate_actor_text_is_detected() {
        assert!(text_too_similar(
            "（把剑放下）不是搪塞。明天公所里，你当面问，我当面答。",
            "（把剑放下）不是搪塞。明天公所里，你当面问，我当面答。"
        ));
        assert!(!text_too_similar(
            "（把剑放下）不是搪塞。明天公所里，你当面问，我当面答。",
            "（把烟袋收好）天亮再走。雾里别答应叫你名字的人。"
        ));
    }

    #[test]
    fn collective_reply_requests_open_more_than_two_slots() {
        assert!(wants_collective_reply(
            "你们三个，各自用一句话说，今晚最该先查什么。"
        ));
        assert!(wants_collective_reply(
            "好。那今晚先查令牌，谁赞成，谁反对？"
        ));
        assert!(wants_collective_reply("每个人说一句。"));
        assert!(wants_collective_reply("你们两位分别说。"));
        assert!(!wants_collective_reply("陆无咎，你怎么看？"));
        assert!(!wants_collective_reply("你们听见有人在哭吗？"));
        assert!(!wants_collective_reply(
            "都别动。先把丹炉的火压下去，再说话。"
        ));
    }

    #[test]
    fn addressed_speakers_only_counts_vocatives() {
        let names = vec!["艾琳".to_string(), "巴伦".to_string(), "米拉".to_string()];
        assert_eq!(addressed_speakers("艾琳，帮我看看。", &names), vec!["艾琳"]);
        assert_eq!(
            addressed_speakers("巴伦，最后一句忠告是什么？", &names),
            vec!["巴伦"]
        );
        assert_eq!(
            addressed_speakers("巴伦爷爷，出发前还要找谁盖章？", &names),
            vec!["巴伦"]
        );
        assert!(addressed_speakers("巴伦爷爷说得对。", &names).is_empty());
        assert!(addressed_speakers("你们听见有人在哭吗？", &names).is_empty());
        assert!(addressed_speakers("艾琳说得对。", &names).is_empty());
        assert_eq!(
            addressed_speakers("再见，艾琳。再见，巴伦。", &names),
            vec!["艾琳", "巴伦"]
        );
        let split_names = vec!["艾达".to_string(), "霍恩".to_string(), "柯拉".to_string()];
        assert_eq!(
            addressed_speakers("我问霍恩：刚才你们这边问出什么了？", &split_names),
            vec!["霍恩"]
        );
        assert_eq!(
            addressed_speakers("艾达，别碰手轮。", &split_names),
            vec!["艾达"]
        );
    }

    #[test]
    fn addressed_speakers_recognizes_surname_and_title() {
        let names = vec![
            "何守拙".to_string(),
            "沈照微".to_string(),
            "周铁栓".to_string(),
        ];
        assert_eq!(
            addressed_speakers("何执事，册子还差哪一页？", &names),
            vec!["何守拙"]
        );
        assert_eq!(
            addressed_speakers("沈师姐，封条按哪边？", &names),
            vec!["沈照微"]
        );
        assert_eq!(
            addressed_speakers("周师兄和沈师姐都来看看。", &names),
            vec!["周铁栓", "沈照微"]
        );
        // 同姓时不能靠“姓+职衔”猜人，避免把话错派给另一个同姓角色。
        let same_surname = vec!["沈照微".to_string(), "沈照白".to_string()];
        assert!(addressed_speakers("沈师姐，封条按哪边？", &same_surname).is_empty());
    }

    #[test]
    fn scene_addressees_prefer_vocative_then_pronoun_then_group() {
        let names = vec!["沈照微".to_string(), "陆无咎".to_string()];
        let directed = resolve_scene_addressees("哦。你不想活了", &names, Some("沈照微"));
        assert_eq!(directed.names, vec!["沈照微"]);
        assert!(!directed.group);
        assert!(directed.expects_reply);

        let explicit = resolve_scene_addressees("陆无咎，你怎么看？", &names, Some("沈照微"));
        assert_eq!(explicit.names, vec!["陆无咎"]);

        let group = resolve_scene_addressees("你们也是这么想的么", &names, Some("沈照微"));
        assert!(group.group);
        assert!(group.names.is_empty());
        assert!(group.expects_reply);

        let quiet = resolve_scene_addressees("嗯", &names, Some("沈照微"));
        assert!(quiet.names.is_empty());
        assert!(!quiet.group);
        assert!(!quiet.expects_reply);
        assert!(is_short_reaction("嗯"));
        assert!(is_short_reaction("哈哈"));
        assert!(!is_short_reaction("嗯，你不想活了"));
    }

    #[test]
    fn reply_target_normalization_accepts_names_and_players() {
        let names = vec!["沈照微".to_string(), "陆无咎".to_string()];
        assert_eq!(
            normalize_reply_to(Some("回复 沈照微"), "陆无咎", &names, "旅人"),
            Some("沈照微".to_string())
        );
        assert_eq!(
            normalize_reply_to(Some("玩家"), "沈照微", &names, "旅人"),
            Some("旅人".to_string())
        );
        assert_eq!(
            normalize_reply_to(Some("沈照微"), "沈照微", &names, "旅人"),
            None
        );
        assert_eq!(
            normalize_reply_to(Some("无关的人"), "陆无咎", &names, "旅人"),
            None
        );
    }

    #[test]
    fn requested_aside_target_reads_explicit_stage_direction() {
        let names = vec!["沈照微".to_string(), "陆无咎".to_string()];
        assert_eq!(
            requested_aside_target(
                "陆无咎，你压低声音，只让沈照微一个人听见：今晚别信何守拙。",
                &names,
                "旅人"
            ),
            Some("沈照微".to_string())
        );
        assert_eq!(
            requested_aside_target("你低声对陆无咎说一句。", &names, "旅人"),
            Some("陆无咎".to_string())
        );
        assert_eq!(
            requested_aside_target(
                "沈照微，你压低声音，只让我一个人听见：别回头。",
                &names,
                "旅人"
            ),
            Some("旅人".to_string())
        );
        assert_eq!(
            requested_aside_target("你耳语给玩家听。", &names, "旅人"),
            Some("旅人".to_string())
        );
        assert_eq!(
            requested_aside_target(
                "隼，你过来，低声只告诉我：公路下面到底埋了什么？",
                &names,
                "旅人"
            ),
            Some("旅人".to_string())
        );
        assert_eq!(
            requested_aside_target(
                "陆无咎，你过来，低声只告诉我一个人：这炉子是谁添的柴？",
                &names,
                "旅人"
            ),
            Some("旅人".to_string())
        );
        assert_eq!(
            requested_aside_target("你别低声下气地对陆无咎说话。", &names, "旅人"),
            None
        );
        assert_eq!(
            requested_aside_target(
                "刚才陆无咎对沈照微低声说了句话，你听见了吗？",
                &names,
                "旅人"
            ),
            None
        );
        assert_eq!(
            requested_aside_target("他低声对沈照微说了什么？", &names, "旅人"),
            None
        );
        assert_eq!(
            requested_aside_target("今晚大家怎么看？", &names, "旅人"),
            None
        );
    }

    #[test]
    fn actor_stream_speaking_reads_partial_json() {
        assert_eq!(
            actor_stream_speaking(r#"{"speak":false,"text":"我退半步。"#),
            Some(false)
        );
        assert_eq!(
            actor_stream_speaking(r#"{"speak": true, "text":"我退半步。"#),
            Some(true)
        );
        assert_eq!(actor_stream_speaking(r#"{"text":"我退半步。"#), None);
        assert_eq!(
            actor_stream_speaking(r#"{"aside":false,"speak":false}"#),
            Some(false)
        );
    }

    #[test]
    fn aside_earshot_only_includes_speaker_and_target() {
        let cast = vec![
            ("沈照微".to_string(), "shen".to_string()),
            ("陆无咎".to_string(), "lu".to_string()),
        ];
        assert_eq!(
            aside_earshot("lu", "沈照微", &cast, "旅人"),
            Some(vec!["lu".to_string(), "shen".to_string()])
        );
        assert_eq!(
            aside_earshot("lu", "旅人", &cast, "旅人"),
            Some(vec!["lu".to_string(), "user".to_string()])
        );
        assert_eq!(aside_earshot("lu", "不在场", &cast, "旅人"), None);
    }

    #[test]
    fn message_earshot_filters_listener_context() {
        let mut message = ChatMessage::assistant("陆无咎", "别让她听见。");
        assert!(message_heard_by(&message, "沈照微"));
        set_message_earshot(
            &mut message,
            Some("沈照微"),
            Some(&["lu".to_string(), "shen".to_string()]),
        );
        assert!(message_heard_by(&message, "lu"));
        assert!(message_heard_by(&message, "shen"));
        assert!(!message_heard_by(&message, "he"));
        assert_eq!(message.extra["dimworld_aside_to"], "沈照微");
    }

    #[test]
    fn scene_round_context_carries_prior_lines_and_baton_fallback() {
        let said = vec![
            SaidLine {
                speaker_id: "erin".to_string(),
                name: "艾琳".to_string(),
                text: "我听见了。".to_string(),
                reply_to: None,
                aside_to: None,
                turn_type: TurnType::Full,
                thread_id: None,
                earshot: None,
            },
            SaidLine {
                speaker_id: "baron".to_string(),
                name: "巴伦".to_string(),
                text: "别急。".to_string(),
                reply_to: Some("艾琳".to_string()),
                aside_to: None,
                turn_type: TurnType::Full,
                thread_id: None,
                earshot: None,
            },
        ];
        let context = scene_round_context(&said, "米拉", false, "米拉");
        assert!(context.contains("[本轮已说]"));
        assert!(context.contains("艾琳：我听见了。"));
        assert!(context.contains("巴伦（回艾琳）：别急。"));
        assert!(context.contains("主接话人米拉没有开口"));
        assert!(context.contains("不要复述"));
        assert!(context.contains("只写当前角色"));
        assert!(context.contains("不要写其他角色"));
    }

    #[test]
    fn scene_round_context_hides_aside_from_other_listeners() {
        let said = vec![
            SaidLine {
                speaker_id: "baron".to_string(),
                name: "巴伦".to_string(),
                text: "别走。".to_string(),
                reply_to: Some("艾琳".to_string()),
                aside_to: Some("艾琳".to_string()),
                turn_type: TurnType::Full,
                thread_id: Some("aside-1-baron-erin".to_string()),
                earshot: Some(vec!["baron".into(), "erin".into()]),
            },
            SaidLine {
                speaker_id: "erin".to_string(),
                name: "艾琳".to_string(),
                text: "我不走。".to_string(),
                reply_to: Some("巴伦".to_string()),
                aside_to: None,
                turn_type: TurnType::Full,
                thread_id: Some("turn-1".to_string()),
                earshot: None,
            },
        ];
        let listener = scene_round_context(&said, "米拉", false, "米拉");
        assert!(!listener.contains("别走。"));
        assert!(listener.contains("艾琳（回巴伦）：我不走。"));
        let target = scene_round_context(&said, "米拉", false, "erin");
        assert!(target.contains("巴伦（低声给艾琳）：别走。"));
    }

    #[test]
    fn actor_text_drops_own_prefix_and_other_speaker_tail() {
        let names = vec![
            "艾琳".to_string(),
            "巴伦".to_string(),
            "米拉".to_string(),
            "沈照微".to_string(),
        ];
        assert_eq!(
            sanitize_actor_text("我看向沈照微：她走了。", "米拉", &names),
            "我看向沈照微"
        );
        assert_eq!(
            sanitize_actor_text(
                "[米拉] [米拉] （把药箱放下）我答过了。\n[巴伦] 别问了。\n[艾琳] 走吧。",
                "米拉",
                &names
            ),
            "（把药箱放下）我答过了。"
        );
        assert_eq!(sanitize_actor_text("【巴伦】别问了。", "米拉", &names), "");
        assert_eq!(
            sanitize_actor_text("[场景] 雨夜。\n（她抬眼）我说。", "米拉", &names),
            "[场景] 雨夜。\n（她抬眼）我说。"
        );
        assert_eq!(
            sanitize_actor_text("[米拉] （她抬眼）我说。[巴伦] 别问了。", "米拉", &names),
            "（她抬眼）我说。"
        );
        assert_eq!(
            sanitize_actor_text("米拉：我答过了。\n巴伦：别问了。", "米拉", &names),
            "我答过了。"
        );
        assert_eq!(sanitize_actor_text("巴伦：别问了。", "米拉", &names), "");
    }

    #[test]
    fn scene_attempts_respect_cost_cap_and_explicit_override() {
        assert_eq!(scene_max_attempts(false, 4, 8), 4);
        assert_eq!(scene_max_attempts(false, 1, 8), 1);
        assert_eq!(scene_max_attempts(true, 4, 8), 8);
        assert_eq!(scene_max_attempts(false, 6, 3), 3);
    }

    #[test]
    fn set_message_reply_to_keeps_existing_extra_fields() {
        let mut message = ChatMessage::assistant("米拉", "别告诉别人。");
        message.extra = serde_json::json!({"speaker_id": "mira"});
        set_message_reply_to(&mut message, Some("巴伦"));
        assert_eq!(message.extra["speaker_id"], "mira");
        assert_eq!(message.extra["dimworld_reply_to"], "巴伦");
    }

    #[test]
    fn set_message_present_keeps_existing_extra_fields() {
        let mut message = ChatMessage::assistant("米拉", "别告诉别人。");
        message.extra = serde_json::json!({"speaker_id": "mira"});
        set_message_present(&mut message, &["mira".to_string(), "lyra".to_string()]);
        assert_eq!(message.extra["speaker_id"], "mira");
        assert_eq!(message.extra["present"][0], "mira");
        assert_eq!(message.extra["present"][1], "lyra");
    }

    #[test]
    fn turn_type_prefers_explicit_but_blocks_hidden_long_lines() {
        assert_eq!(
            TurnType::resolve(Some("reaction"), "嗯。"),
            TurnType::Reaction
        );
        assert_eq!(
            TurnType::resolve(Some("reaction"), "我把剑横在门口，谁也别想进来。"),
            TurnType::Full
        );
        assert_eq!(
            TurnType::resolve(Some("nonverbal"), "（把伞收起）"),
            TurnType::Nonverbal
        );
        assert_eq!(
            TurnType::resolve(Some("pass"), "我还在这里。"),
            TurnType::Full
        );
        assert_eq!(TurnType::resolve(None, "（沉默）"), TurnType::Nonverbal);
        assert_eq!(TurnType::resolve(None, "好。"), TurnType::Reaction);
    }

    #[test]
    fn private_thread_ids_pair_both_directions() {
        let actors = vec![
            ("沈照微".to_string(), "shen".to_string()),
            ("陆无咎".to_string(), "lu".to_string()),
        ];
        let left = thread_id_for_reply(3, "turn-3", "shen", Some("陆无咎"), &actors);
        let right = thread_id_for_reply(3, "turn-3", "lu", Some("沈照微"), &actors);
        assert_eq!(left, right);
        assert_eq!(left, "aside-3-lu-shen");
    }

    #[test]
    fn active_private_thread_continues_alternating_aside() {
        let thread = "aside-3-lu-shen".to_string();
        let said = vec![
            SaidLine {
                speaker_id: "shen".to_string(),
                name: "沈照微".to_string(),
                text: "别出声。".to_string(),
                reply_to: None,
                aside_to: Some("陆无咎".to_string()),
                turn_type: TurnType::Full,
                thread_id: Some(thread.clone()),
                earshot: Some(vec!["shen".into(), "lu".into()]),
            },
            SaidLine {
                speaker_id: "lu".to_string(),
                name: "陆无咎".to_string(),
                text: "怎么了。".to_string(),
                reply_to: None,
                aside_to: Some("沈照微".to_string()),
                turn_type: TurnType::Full,
                thread_id: Some(thread),
                earshot: Some(vec!["shen".into(), "lu".into()]),
            },
        ];
        let actors = vec![
            ("沈照微".to_string(), "shen".to_string()),
            ("陆无咎".to_string(), "lu".to_string()),
        ];
        let active = active_private_thread(&said, &actors).expect("侧对话应续写");
        assert_eq!(active.next_id, "shen");
        assert_eq!(active.other_id, "lu");
        assert_eq!(active.other_name, "陆无咎");
    }

    #[test]
    fn active_private_thread_starts_from_single_aside() {
        let said = vec![SaidLine {
            speaker_id: "lyra".to_string(),
            name: "Lyra".to_string(),
            text: "今晚谁在门外？".to_string(),
            reply_to: Some("Rowan".to_string()),
            aside_to: Some("Rowan".to_string()),
            turn_type: TurnType::Full,
            thread_id: Some("aside-1-lyra-rowan".to_string()),
            earshot: Some(vec!["lyra".into(), "rowan".into()]),
        }];
        let actors = vec![
            ("Lyra".to_string(), "lyra".to_string()),
            ("Rowan".to_string(), "rowan".to_string()),
        ];
        let active = active_private_thread(&said, &actors).expect("第一句低声后应让目标回应");
        assert_eq!(active.next_id, "rowan");
        assert_eq!(active.other_name, "Lyra");
    }

    #[test]
    fn large_cast_focus_keeps_small_cluster_and_saved_focus() {
        let cards: Vec<(String, CharacterCard)> = (0..10)
            .map(|index| {
                (
                    format!("id{index}"),
                    CharacterCard {
                        id: format!("id{index}"),
                        name: format!("角色{index}"),
                        ..Default::default()
                    },
                )
            })
            .collect();
        let group = Group {
            id: "inn".into(),
            members: cards.iter().map(|(id, _)| id.clone()).collect(),
            ..Default::default()
        };
        let silence = HashMap::new();
        let focus = select_scene_focus(
            &cards,
            &["角色9".to_string()],
            "id0",
            None,
            &["id1".to_string()],
            &group,
            "角色9 在吗",
            &silence,
            3,
        );
        assert_eq!(focus.len(), 3);
        assert!(focus.iter().any(|id| id == "id9"));
        assert!(focus.iter().any(|id| id == "id0"));
        assert!(focus.iter().any(|id| id == "id1"));
        assert_eq!(scene_focus_limit(3), 3);
        assert_eq!(scene_focus_limit(6), 4);
        assert_eq!(scene_focus_limit(10), 3);
    }

    #[test]
    fn actor_priority_rotates_away_from_last_public_speaker() {
        let mut group = Group {
            id: "inn".into(),
            members: vec!["lyra".into(), "rowan".into()],
            ..Default::default()
        };
        group.member_config.insert(
            "lyra".into(),
            dimworld_domain::GroupMemberConfig {
                weight: 2,
                ..Default::default()
            },
        );
        let fresh = actor_priority(&group, "今晚怎么样", "lyra", "Lyra", 0, None, 0);
        let rotated = actor_priority(&group, "今晚怎么样", "lyra", "Lyra", 0, Some("lyra"), 0);
        assert_eq!(fresh - rotated, 180);
        // 久未开口的人要压过刚刚说过话的人，避免只有最近两三个人轮流开口。
        let silent = actor_priority(&group, "今晚怎么样", "lyra", "Lyra", 0, Some("lyra"), 12);
        assert!(silent > rotated);
    }

    struct PacedActorModel {
        chunks: Vec<(ChatDelta, u64)>,
    }

    #[async_trait::async_trait]
    impl ModelPort for PacedActorModel {
        async fn stream_chat(
            &self,
            _request: ChatRequest,
        ) -> Result<dimworld_llm::ChatStream, dimworld_llm::LlmError> {
            let items: Vec<(Result<ChatDelta, dimworld_llm::LlmError>, u64)> = self
                .chunks
                .iter()
                .cloned()
                .map(|(chunk, delay)| (Ok(chunk), delay))
                .collect();
            let stream = futures_util::stream::iter(items).then(|(item, delay)| async move {
                sleep(Duration::from_millis(delay)).await;
                item
            });
            Ok(dimworld_llm::ChatStream::new(stream))
        }
    }

    #[tokio::test]
    async fn actor_attempt_stops_when_same_beat_speaker_adds_twelve_chars() {
        let model: Arc<dyn ModelPort> = Arc::new(PacedActorModel {
            chunks: vec![
                (
                    ChatDelta::Content("{\"speak\":true,\"text\":\"我先说一句".into()),
                    5,
                ),
                (ChatDelta::Content("话，你等".into()), 5),
                (ChatDelta::Content("我把这句说完。\"}".into()), 5),
                (ChatDelta::Reasoning("还在想".into()), 500),
            ],
        });
        let (baton_tx, baton_rx) = tokio::sync::watch::channel(String::new());
        let (tx, _rx) = tokio::sync::mpsc::channel(64);
        let partial = Arc::new(std::sync::Mutex::new(String::new()));
        let attempt = run_actor_attempt(
            model,
            ChatRequest::default(),
            "shen",
            "沈照微",
            true,
            false,
            None,
            partial.clone(),
            Some(baton_rx),
            &tx,
        );
        let trigger = async {
            sleep(Duration::from_millis(60)).await;
            baton_tx
                .send("主接话人又说了十二个字以上的新内容".into())
                .expect("baton watch 应仍开着");
        };
        let ((result, interrupted), _) = tokio::join!(attempt, trigger);
        assert!(interrupted, "同拍新增 12 字且自己已开口时应打断");
        assert!(result.is_err());
        let draft = partial.lock().map(|text| text.clone()).unwrap_or_default();
        assert!(
            draft.chars().count() >= 8,
            "打断时应已经有可替换的草稿：{draft}"
        );
    }

    #[test]
    fn actor_replace_wire_event_is_explicit() {
        let event = StreamEvent::ActorReplace {
            speaker_id: "shen".into(),
            speaker_name: "沈照微".into(),
            text: "我改口。".into(),
        };
        let value = serde_json::to_value(&event).expect("事件应能序列化");
        assert_eq!(value["type"], "actor_replace");
        assert_eq!(value["speaker_name"], "沈照微");
        assert_eq!(value["text"], "我改口。");
    }

    #[test]
    fn actor_revision_context_keeps_draft_and_heard_line() {
        let context = actor_revision_context("我先说一句", "后面那句已经说完了");
        assert!(context.contains("我先说一句"));
        assert!(context.contains("后面那句已经说完了"));
        assert!(context.contains("不要复述"));
    }

    struct RewritingActorModel {
        calls: std::sync::atomic::AtomicUsize,
    }

    #[async_trait::async_trait]
    impl ModelPort for RewritingActorModel {
        async fn stream_chat(
            &self,
            _request: ChatRequest,
        ) -> Result<dimworld_llm::ChatStream, dimworld_llm::LlmError> {
            let call = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let chunks: Vec<(ChatDelta, u64)> = if call == 0 {
                vec![
                    (
                        ChatDelta::Content("{\"speak\":true,\"text\":\"我先说一句".into()),
                        5,
                    ),
                    (ChatDelta::Content("话，你等".into()), 5),
                    (ChatDelta::Reasoning("还在想".into()), 500),
                ]
            } else {
                vec![(
                    ChatDelta::Content(
                        "{\"speak\":true,\"text\":\"我改口了。这才是我最后说的。\",\"turn_type\":\"full\"}"
                            .into(),
                    ),
                    1,
                )]
            };
            let items: Vec<(Result<ChatDelta, dimworld_llm::LlmError>, u64)> = chunks
                .into_iter()
                .map(|(chunk, delay)| (Ok(chunk), delay))
                .collect();
            let stream = futures_util::stream::iter(items).then(|(item, delay)| async move {
                sleep(Duration::from_millis(delay)).await;
                item
            });
            Ok(dimworld_llm::ChatStream::new(stream))
        }
    }

    #[tokio::test]
    async fn actor_plan_rewrites_once_and_returns_the_new_line() {
        let root = std::env::temp_dir().join(format!(
            "dimworld-actor-rewrite-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).expect("临时目录应能创建");
        let store = dimworld_store::Store::new(&root).expect("临时 store 应能打开");
        let model: Arc<dyn ModelPort> = Arc::new(RewritingActorModel {
            calls: std::sync::atomic::AtomicUsize::new(0),
        });
        let engine = Engine::new(store, model.clone(), dimworld_core::EngineConfig::default());
        let plan = SceneActorPlan {
            id: "shen".into(),
            name: "沈照微".into(),
            card: CharacterCard::default(),
            request: ChatRequest {
                messages: vec![InMessage::new("user", "丹炉里有什么？")],
                ..ChatRequest::default()
            },
            timed_world_info: TimedWorldInfo::default(),
            variables: std::collections::BTreeMap::new(),
            user_name: "玩家".into(),
            prompt_tokens: 0,
            order: 0,
            priority: 0,
            reaction_only: false,
            reaction_required: false,
            progress: None,
            beat_contract: None,
        };
        let (baton_tx, baton_rx) = tokio::sync::watch::channel(String::new());
        let (tx, mut rx) = tokio::sync::mpsc::channel(128);
        let run = run_actor_plan(
            &engine,
            model,
            &[],
            &[],
            "test-chat",
            plan,
            Some("[同拍已开口] 主接话人刚说到：「丹炉里」。".into()),
            Some(baton_rx),
            &tx,
        );
        let trigger = async {
            sleep(Duration::from_millis(60)).await;
            baton_tx
                .send("主接话人又说了十二个字以上的新内容".into())
                .expect("baton watch 应仍开着");
        };
        let (outcome, _) = tokio::join!(run, trigger);
        if let ActorOutcome::Draft(draft) = outcome {
            assert_eq!(draft.text, "我改口了。这才是我最后说的。");
        } else {
            panic!("应返回改写后的草稿");
        }
        let mut wire = String::new();
        while let Ok(item) = rx.try_recv() {
            let event = item.expect("SSE 事件应可发送");
            let response =
                axum::response::Sse::new(futures_util::stream::iter(vec![Ok::<
                    _,
                    std::convert::Infallible,
                >(event)]))
                .into_response();
            let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .expect("SSE body 应可读取");
            wire.push_str(&String::from_utf8_lossy(&bytes));
        }
        assert!(
            wire.contains("\"type\":\"actor_replace\""),
            "重写后应发出 actor_replace 事件：{wire}"
        );
        let _ = std::fs::remove_dir_all(root);
    }
}
